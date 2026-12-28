//! Read-only static inspection of a project directory.
//!
//! A parallel directory pass collects file statistics, TODO-style comments, and
//! structural signals. Source files are only ever read as bytes; no package
//! manager or build tool is invoked.

use crate::core::discovery::{canonical_path, is_noise_dir, ScanFilter};
use crate::core::model::{ProjectInfo, StructureInfo, TodoItem};
use crate::core::paths::cache_dir;
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

const MAX_TODOS: usize = 300;
const MAX_TODO_FILE_BYTES: u64 = 512 * 1024;
const MAX_TODO_LINE_CHARS: usize = 200;
const MAX_DEPENDENCIES: usize = 60;
const MAX_TECH_STACK: usize = 6;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec"];

const LOCK_FILES: &[&str] = &[
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "cargo.lock",
    "poetry.lock",
    "pipfile.lock",
    "go.sum",
];

/// Extensions eligible for TODO extraction.
const TEXT_EXTENSIONS: &[&str] = &[
    "rs",
    "ts",
    "tsx",
    "js",
    "jsx",
    "mjs",
    "cjs",
    "py",
    "go",
    "java",
    "kt",
    "c",
    "cc",
    "cpp",
    "h",
    "hpp",
    "cs",
    "rb",
    "php",
    "swift",
    "vue",
    "svelte",
    "html",
    "css",
    "scss",
    "less",
    "sql",
    "sh",
    "ps1",
    "bat",
    "md",
    "txt",
    "yml",
    "yaml",
    "json",
    "toml",
    "ini",
    "xml",
    "dockerfile",
    "gradle",
    "lua",
    "zig",
    "dart",
    "ex",
    "exs",
    "erl",
    "hs",
    "clj",
    "r",
    "m",
    "mm",
];

/// Source-code extensions mapped to display language names (config/data/doc
/// formats are deliberately excluded from `languages`).
/// Direct match avoids a linear scan of the table for every file.
fn language_of(ext: &str) -> Option<&'static str> {
    let lang = match ext {
        "rs" => "Rust",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" => "Kotlin",
        "c" => "C",
        "cc" | "cpp" | "h" | "hpp" => "C++",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "html" => "HTML",
        "css" | "scss" | "less" => "CSS",
        "sql" => "SQL",
        "sh" | "ps1" | "bat" => "Shell",
        "lua" => "Lua",
        "zig" => "Zig",
        "dart" => "Dart",
        "ex" | "exs" => "Elixir",
        "erl" => "Erlang",
        "hs" => "Haskell",
        "clj" => "Clojure",
        "r" => "R",
        "m" | "mm" => "Objective-C",
        _ => return None,
    };
    Some(lang)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticScan {
    pub todos: Vec<TodoItem>,
    pub structure: StructureInfo,
    pub last_modified: Option<i64>,
    pub file_count: usize,
    pub total_bytes: u64,
}

fn todo_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(TODO|FIXME|HACK)\b").expect("valid TODO regex"))
}

/// Extension of an already-lowercased file name, borrowed (no allocation).
fn ext_of_lower(lower: &str) -> &str {
    match Path::new(lower).extension().and_then(|e| e.to_str()) {
        Some(ext) => ext,
        None if lower == "dockerfile" => "dockerfile",
        None => "",
    }
}

/// `lower` must already be lowercase (as produced by the walker loop).
fn is_text_file(lower: &str) -> bool {
    if lower.ends_with(".min.js") || lower.ends_with(".min.css") || LOCK_FILES.contains(&lower) {
        return false;
    }
    TEXT_EXTENSIONS.contains(&ext_of_lower(lower))
}

fn relative_slash(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn read_limited(path: &Path, len: u64) -> Option<String> {
    if len > MAX_MANIFEST_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect()
}

/// Byte-level prefilter for `(?i)\b(TODO|FIXME|HACK)\b`.
/// Also handle the Kelvin sign that matches K under Unicode case folding.
/// Common inputs take the ASCII `todo`/`fixme`/`hack`
/// path. The regex decides final word boundaries and the matched kind.
fn has_todo_keyword(bytes: &[u8]) -> bool {
    for (i, &b) in bytes.iter().enumerate() {
        match b.to_ascii_lowercase() {
            b't' if bytes
                .get(i..i + 4)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"todo")) =>
            {
                return true
            }
            b'f' if bytes
                .get(i..i + 5)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"fixme")) =>
            {
                return true
            }
            b'h' if bytes
                .get(i..i + 4)
                .is_some_and(|s| s.eq_ignore_ascii_case(b"hack"))
                || bytes
                    .get(i..i + 6)
                    .is_some_and(|s| s.eq_ignore_ascii_case("hacK".as_bytes())) =>
            {
                return true
            }
            _ => {}
        }
    }
    false
}

fn extract_todos(path: &Path, project_root: &Path, todos: &mut Vec<TodoItem>) {
    if todos.len() >= MAX_TODOS {
        return;
    }
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    if bytes.contains(&0) || !has_todo_keyword(&bytes) {
        return;
    }
    let text = String::from_utf8_lossy(&bytes);
    let re = todo_re();
    let mut rel: Option<String> = None;
    for (idx, line) in text.lines().enumerate() {
        if let Some(caps) = re.captures(line) {
            let file = rel
                .get_or_insert_with(|| relative_slash(path, project_root))
                .clone();
            todos.push(TodoItem {
                file,
                line: idx + 1,
                kind: caps[1].to_ascii_uppercase(),
                content: truncate_chars(line.trim(), MAX_TODO_LINE_CHARS),
            });
            if todos.len() >= MAX_TODOS {
                break;
            }
        }
    }
}

/// Strip version constraints from a Python requirement string.
fn clean_py_dep(raw: &str) -> Option<String> {
    let line = raw.split('#').next().unwrap_or("").trim();
    if line.is_empty() || line.starts_with('-') || line.starts_with("git+") {
        return None;
    }
    let name = line
        .split(|c: char| c.is_whitespace() || "<>=!~;[(".contains(c))
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| c == '"' || c == '\'' || c == ',');
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn parse_package_json(text: &str, deps: &mut BTreeSet<String>) -> HashSet<String> {
    let mut names = HashSet::new();
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return names;
    };
    for section in ["dependencies", "devDependencies"] {
        if let Some(obj) = value.get(section).and_then(|v| v.as_object()) {
            for key in obj.keys() {
                deps.insert(key.clone());
                names.insert(key.to_ascii_lowercase());
            }
        }
    }
    names
}

fn parse_cargo_toml(text: &str, deps: &mut BTreeSet<String>) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if section == "dependencies" {
            if let Some((key, _)) = trimmed.split_once('=') {
                let key = key.trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() {
                    deps.insert(key.to_string());
                    names.insert(key.to_ascii_lowercase());
                }
            }
        } else if let Some(pkg) = section.strip_prefix("dependencies.") {
            let pkg = pkg.trim().trim_matches('"').trim_matches('\'');
            if !pkg.is_empty() {
                deps.insert(pkg.to_string());
                names.insert(pkg.to_ascii_lowercase());
            }
        }
    }
    names
}

fn parse_py_dep_array(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in body.split(',') {
        let part = raw
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim();
        if let Some(name) = clean_py_dep(part) {
            out.push(name);
        }
    }
    out
}

fn parse_pyproject_toml(text: &str, deps: &mut BTreeSet<String>) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut section = String::new();
    let mut in_array = false;
    let mut array_buf = String::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if in_array {
            let code = trimmed.split('#').next().unwrap_or("");
            array_buf.push(' ');
            array_buf.push_str(code);
            if code.contains(']') {
                for name in parse_py_dep_array(&array_buf) {
                    let lower = name.to_ascii_lowercase();
                    deps.insert(name);
                    names.insert(lower);
                }
                in_array = false;
                array_buf.clear();
            }
            continue;
        }
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if section == "project" && trimmed.starts_with("dependencies") {
            if let Some((_, rhs)) = trimmed.split_once('=') {
                let rhs = rhs.trim();
                if let Some(start) = rhs.find('[') {
                    let after = &rhs[start + 1..];
                    if let Some(end) = after.find(']') {
                        for name in parse_py_dep_array(&after[..end]) {
                            let lower = name.to_ascii_lowercase();
                            deps.insert(name);
                            names.insert(lower);
                        }
                    } else {
                        in_array = true;
                        array_buf.push_str(after.split('#').next().unwrap_or(""));
                    }
                }
            }
        } else if matches!(
            section.as_str(),
            "dependencies" | "tool.poetry.dependencies" | "tool.poetry.dev-dependencies"
        ) {
            if let Some((key, _)) = trimmed.split_once('=') {
                let key = key.trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() && !key.eq_ignore_ascii_case("python") {
                    deps.insert(key.to_string());
                    names.insert(key.to_ascii_lowercase());
                }
            }
        }
    }
    names
}

fn parse_requirements(text: &str, deps: &mut BTreeSet<String>) -> HashSet<String> {
    let mut names = HashSet::new();
    for line in text.lines() {
        if let Some(name) = clean_py_dep(line) {
            let lower = name.to_ascii_lowercase();
            deps.insert(name);
            names.insert(lower);
        }
    }
    names
}

fn parse_go_mod(text: &str, deps: &mut BTreeSet<String>) {
    let mut in_require = false;
    for line in text.lines() {
        let trimmed = line.split("//").next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "require (" || trimmed.starts_with("require (") {
            in_require = true;
            continue;
        }
        if in_require {
            if trimmed == ")" {
                in_require = false;
                continue;
            }
            if let Some(module) = trimmed.split_whitespace().next() {
                deps.insert(module.trim_matches('"').to_string());
            }
        } else if let Some(rest) = trimmed.strip_prefix("require ") {
            if let Some(module) = rest.split_whitespace().next() {
                deps.insert(module.trim_matches('"').to_string());
            }
        }
    }
}

/// Parsed root manifests shared by dependency extraction and tech detection,
/// so each manifest is read and parsed only once.
struct ParsedManifests {
    deps: BTreeSet<String>,
    npm_names: HashSet<String>,
    py_names: HashSet<String>,
}

fn parse_manifests(files: &HashMap<String, String>) -> ParsedManifests {
    let mut parsed = ParsedManifests {
        deps: BTreeSet::new(),
        npm_names: HashSet::new(),
        py_names: HashSet::new(),
    };
    if let Some(text) = files.get("package.json") {
        parsed.npm_names = parse_package_json(text, &mut parsed.deps);
    }
    if let Some(text) = files.get("cargo.toml") {
        parse_cargo_toml(text, &mut parsed.deps);
    }
    if let Some(text) = files.get("pyproject.toml") {
        parsed
            .py_names
            .extend(parse_pyproject_toml(text, &mut parsed.deps));
    }
    if let Some(text) = files.get("requirements.txt") {
        parsed
            .py_names
            .extend(parse_requirements(text, &mut parsed.deps));
    }
    if let Some(text) = files.get("go.mod") {
        parse_go_mod(text, &mut parsed.deps);
    }
    parsed
}

fn detect_tech_stack(
    workflows: bool,
    files: &HashMap<String, String>,
    manifests: &ParsedManifests,
) -> Vec<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut push = |name: &str| {
        if !stack.iter().any(|s| s == name) {
            stack.push(name.to_string());
        }
    };

    let npm_names = &manifests.npm_names;
    // Primary application frameworks first, then ecosystems, infra, tooling.
    for (marker, label) in [
        ("react", "React"),
        ("next", "Next.js"),
        ("vue", "Vue"),
        ("svelte", "Svelte"),
        ("@angular/core", "Angular"),
        ("@tauri-apps/cli", "Tauri"),
        ("@tauri-apps/api", "Tauri"),
        ("tauri", "Tauri"),
        ("express", "Express"),
        ("electron", "Electron"),
    ] {
        if npm_names.contains(marker) {
            push(label);
        }
    }

    if let Some(text) = files.get("cargo.toml") {
        push("Rust");
        if text.to_ascii_lowercase().contains("tauri") {
            push("Tauri");
        }
    }

    let py_names = &manifests.py_names;
    for (marker, label) in [
        ("django", "Django"),
        ("flask", "Flask"),
        ("fastapi", "FastAPI"),
    ] {
        if py_names.contains(marker) {
            push(label);
        }
    }

    if files.contains_key("go.mod") {
        push("Go");
    }
    if files.contains_key("pom.xml") {
        push("Maven");
    }
    if files.contains_key("build.gradle") || files.contains_key("build.gradle.kts") {
        push("Gradle");
    }
    if files.contains_key("docker-compose.yml")
        || files.contains_key("docker-compose.yaml")
        || files.contains_key("dockerfile")
    {
        push("Docker");
    }
    if workflows {
        push("GitHub Actions");
    }
    if !py_names.is_empty() {
        push("Python");
    }
    for (marker, label) in [
        ("vite", "Vite"),
        ("webpack", "Webpack"),
        ("tailwindcss", "Tailwind CSS"),
        ("typescript", "TypeScript"),
        ("@prisma/client", "Prisma"),
        ("prisma", "Prisma"),
        ("jest", "Jest"),
        ("vitest", "Vitest"),
    ] {
        if npm_names.contains(marker) {
            push(label);
        }
    }
    stack.truncate(MAX_TECH_STACK);
    stack
}

/// Collect small root-level manifest files (keyed by lowercase file name).
fn read_root_files(root: &Path, filter: &ScanFilter) -> (HashMap<String, String>, bool) {
    let mut files = HashMap::new();
    let mut has_readme = false;
    let skip = filter.in_dir(root);
    let Ok(entries) = fs::read_dir(root) else {
        return (files, false);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        if skip(&lower) || !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        if lower.starts_with("readme") {
            has_readme = true;
        }
        if matches!(
            lower.as_str(),
            "package.json"
                | "cargo.toml"
                | "pyproject.toml"
                | "requirements.txt"
                | "go.mod"
                | "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
                | "docker-compose.yml"
                | "docker-compose.yaml"
                | "dockerfile"
                | "pytest.ini"
        ) || lower.starts_with("jest.config.")
            || lower.starts_with("vitest.config.")
        {
            let Ok(meta) = entry.metadata() else { continue };
            if let Some(text) = read_limited(&entry.path(), meta.len()) {
                files.insert(lower, text);
            }
        }
    }
    (files, has_readme)
}

// Entry positions, from the project root down to a source run. These keep
// the original depth-first order even when siblings are visited in parallel.
type Position = Vec<usize>;

struct SourceRun {
    position: Position,
    dir: PathBuf,
    names: Vec<OsString>,
}

#[derive(Default)]
struct FileIndex {
    file_count: usize,
    total_bytes: u64,
    last_modified: Option<i64>,
    checksum: u64,
    has_tests: bool,
    lang_counts: HashMap<&'static str, usize>,
    children: Vec<(Position, PathBuf)>,
    // Store file names relative to their parent once, not a full path per source file.
    sources: Vec<SourceRun>,
}

impl FileIndex {
    fn visit(&mut self, mut position: Position, dir: PathBuf, filter: &ScanFilter) {
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        let skip = filter.in_dir(&dir);
        let mut signature = DefaultHasher::new();
        dir.as_os_str().hash(&mut signature);
        let mut names = Vec::new();
        position.push(0);
        for (i, entry) in entries.flatten().enumerate() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let lower = name.to_string_lossy().to_lowercase();
            if skip(&lower) {
                continue;
            }
            if kind.is_dir() {
                if !is_noise_dir(&lower) {
                    self.has_tests |= TEST_DIRS.contains(&lower.as_str());
                    if !names.is_empty() {
                        self.sources.push(SourceRun {
                            position: position.clone(),
                            dir: dir.clone(),
                            names: std::mem::take(&mut names),
                        });
                    }
                    *position.last_mut().unwrap() = i;
                    self.children.push((position.clone(), entry.path()));
                    *position.last_mut().unwrap() = i + 1;
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let time = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            // Include each name and high-resolution mtime. A rename or an edit to a
            // file older than the newest one must invalidate the previous TODO list.
            (name.as_os_str(), meta.len(), time).hash(&mut signature);
            self.file_count += 1;
            self.total_bytes += meta.len();
            self.last_modified = self.last_modified.max(time.map(|t| t.as_secs() as i64));

            self.has_tests |= lower.contains("test")
                || lower.contains("spec")
                || lower.starts_with("jest.config.");
            if let Some(lang) = language_of(ext_of_lower(&lower)) {
                *self.lang_counts.entry(lang).or_default() += 1;
            }
            if meta.len() <= MAX_TODO_FILE_BYTES && is_text_file(&lower) {
                names.push(name);
            }
        }
        self.checksum ^= signature.finish();
        if !names.is_empty() {
            self.sources.push(SourceRun {
                position,
                dir,
                names,
            });
        }
    }

    fn merge(mut self, other: Self) -> Self {
        self.file_count += other.file_count;
        self.total_bytes += other.total_bytes;
        self.last_modified = self.last_modified.max(other.last_modified);
        self.checksum ^= other.checksum;
        self.has_tests |= other.has_tests;
        for (lang, count) in other.lang_counts {
            *self.lang_counts.entry(lang).or_default() += count;
        }
        self.children.extend(other.children);
        self.sources.extend(other.sources);
        self
    }

    // Process a level at a time with the existing Rayon pool. No recursion,
    // per-file tasks, or open directory handles across levels.
    fn collect(root: &Path, filter: &ScanFilter) -> Self {
        let mut index = Self::default();
        index.visit(Vec::new(), root.to_path_buf(), filter);
        while !index.children.is_empty() {
            let level = std::mem::take(&mut index.children)
                .into_par_iter()
                .fold(Self::default, |mut batch, (position, dir)| {
                    batch.visit(position, dir, filter);
                    batch
                })
                .reduce(Self::default, Self::merge);
            index = index.merge(level);
        }
        index
    }

    fn read_todos(&mut self, root: &Path) -> Vec<TodoItem> {
        let mut todos = Vec::new();
        // Bounded batches preserve traversal order and stop reading as soon as
        // the cap is reached. No source is opened on a cache hit.
        self.sources
            .sort_unstable_by(|a, b| a.position.cmp(&b.position));
        let mut files = self
            .sources
            .iter()
            .flat_map(|run| run.names.iter().map(|name| run.dir.join(name)));
        while todos.len() < MAX_TODOS {
            let batch: Vec<_> = files.by_ref().take(64).collect();
            if batch.is_empty() {
                break;
            }
            let matches: Vec<_> = batch
                .par_iter()
                .map(|path| {
                    let mut items = Vec::new();
                    extract_todos(path, root, &mut items);
                    items
                })
                .collect();
            todos.extend(matches.into_iter().flatten().take(MAX_TODOS - todos.len()));
        }
        todos
    }
}

/// A single metadata pass is shared by full scans and cache validation.
/// Git is always collected separately, so a commit alone need not re-read sources.
pub(crate) fn inspect_static(
    project_path: &Path,
    filter: &ScanFilter,
    previous: Option<&ProjectInfo>,
) -> (StaticScan, String, bool) {
    let mut index = FileIndex::collect(project_path, filter);
    let github = project_path.join(".github");
    let workflow_dir = github.join("workflows");
    let workflows =
        !filter.excludes(&github) && !filter.excludes(&workflow_dir) && workflow_dir.is_dir();
    let fingerprint = format!(
        "v2|{}|{}|{:016x}|{}",
        index.file_count, index.total_bytes, index.checksum, workflows
    );
    if let Some(old) = previous.filter(|old| old.fingerprint == fingerprint) {
        return (
            StaticScan {
                todos: old.todos.clone(),
                structure: old.structure.clone(),
                last_modified: index.last_modified,
                file_count: index.file_count,
                total_bytes: index.total_bytes,
            },
            fingerprint,
            true,
        );
    }
    let todos = index.read_todos(project_path);
    let FileIndex {
        file_count,
        total_bytes,
        last_modified,
        lang_counts,
        mut has_tests,
        ..
    } = index;

    // `read_root_files` detects README case-insensitively (e.g. "ReadMe.MD").
    let (root_files, has_readme) = read_root_files(project_path, filter);
    if root_files.contains_key("pytest.ini")
        || root_files
            .keys()
            .any(|k| k.starts_with("jest.config.") || k.starts_with("vitest.config."))
    {
        has_tests = true;
    }

    let mut lang_vec: Vec<(&str, usize)> = lang_counts.into_iter().collect();
    lang_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let languages: Vec<String> = lang_vec
        .into_iter()
        .take(5)
        .map(|(lang, _)| lang.to_string())
        .collect();

    let manifests = parse_manifests(&root_files);
    let tech_stack = detect_tech_stack(workflows, &root_files, &manifests);
    let dependencies: Vec<String> = manifests.deps.into_iter().take(MAX_DEPENDENCIES).collect();

    (
        StaticScan {
            todos,
            structure: StructureInfo {
                languages,
                tech_stack,
                has_readme,
                has_tests,
                dependencies,
                file_count,
            },
            last_modified,
            file_count,
            total_bytes,
        },
        fingerprint,
        false,
    )
}

pub fn scan_static(project_path: &Path) -> StaticScan {
    let mut filter = ScanFilter::default();
    filter.exclude_cache(&canonical_path(&cache_dir()));
    inspect_static(project_path, &filter, None).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::ensure_cache_dir;
    use std::time::{Duration, SystemTime};
    use tempfile::Builder;

    fn fixture() -> tempfile::TempDir {
        let cache = ensure_cache_dir().expect("cache dir under E:\\Anoryn\\Pulseboard\\cache");
        Builder::new()
            .prefix("pb-static-")
            .tempdir_in(cache)
            .expect("create fixture tempdir")
    }

    fn write_file(root: &Path, rel: &str, content: &str, mtime: u64) -> PathBuf {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, content).unwrap();
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(mtime);
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(t)
            .unwrap();
        path
    }

    #[test]
    fn scans_todos_structure_and_mtime() {
        let dir = fixture();
        let root = dir.path();
        let base = 1_600_000_000;

        write_file(root, "README.md", "# Demo\n", base);
        write_file(
            root,
            "src/main.rs",
            "fn main() {\n  // TODO: implement loader\n  let x = 1; // FIXME: overflow\n  /* HACK: temporary */\n}\n",
            base,
        );
        let long = format!("// TODO: {}", "x".repeat(300));
        write_file(root, "src/long.rs", &long, base);
        write_file(root, "src/app.ts", "export const a = 1;\n", base);
        write_file(root, "src/util.ts", "export const b = 2;\n", base);
        write_file(root, "tests/test_app.py", "def test_ok(): pass\n", base);
        write_file(
            root,
            "node_modules/dep/index.js",
            "// TODO: should be ignored\n",
            base,
        );
        write_file(root, ".hidden/secret.rs", "// TODO: hidden dir\n", base);
        write_file(root, "src/app.min.js", "// TODO: minified\n", base);
        write_file(root, "package-lock.json", "{\"todo\": 1}\n", base);
        write_file(root, "binary.bin", "\0TODO\0", base);
        write_file(
            root,
            "package.json",
            r#"{"dependencies":{"react":"^18.0.0","@tauri-apps/api":"^2"},"devDependencies":{"vite":"^6","vitest":"^3"}}"#,
            base,
        );
        write_file(
            root,
            "Cargo.toml",
            "[package]\nname = \"demo\"\n\n[dependencies]\nserde = \"1\"\n\n[dependencies.tokio]\nversion = \"1\"\n",
            base,
        );
        write_file(
            root,
            "pyproject.toml",
            "[project]\ndependencies = [\n  \"django>=4.2\",\n  \"requests[security]>=2.0\",\n]\n",
            base,
        );
        write_file(
            root,
            "requirements.txt",
            "# comment\nflask==3.0.0\n\necharts>=5\n",
            base,
        );
        write_file(
            root,
            "go.mod",
            "module example.com/demo\n\nrequire (\n  github.com/foo/bar v1.2.3 // comment\n)\n",
            base,
        );
        write_file(root, "docker-compose.yml", "services: {}\n", base);
        write_file(root, ".github/workflows/ci.yml", "name: ci\n", base);
        // Newest mtime in the fixture.
        write_file(root, "src/newest.rs", "// fresh\n", 2_000_000_000);

        let scan = scan_static(root);

        // TODO extraction: correct file, 1-based line, uppercase kind, trimmed content.
        assert_eq!(scan.todos.len(), 4, "todos: {:?}", scan.todos);
        let main_todos: Vec<&TodoItem> = scan
            .todos
            .iter()
            .filter(|t| t.file == "src/main.rs")
            .collect();
        assert_eq!(main_todos.len(), 3);
        assert_eq!(main_todos[0].line, 2);
        assert_eq!(main_todos[0].kind, "TODO");
        assert_eq!(main_todos[0].content, "// TODO: implement loader");
        assert_eq!(main_todos[1].line, 3);
        assert_eq!(main_todos[1].kind, "FIXME");
        assert_eq!(main_todos[2].line, 4);
        assert_eq!(main_todos[2].kind, "HACK");
        let long_todo = scan.todos.iter().find(|t| t.file == "src/long.rs").unwrap();
        assert_eq!(long_todo.content.chars().count(), 200);
        assert!(!scan.todos.iter().any(|t| t.file.contains("node_modules")));
        assert!(!scan.todos.iter().any(|t| t.file.starts_with(".hidden")));
        assert!(!scan.todos.iter().any(|t| t.file.contains(".min.js")));
        assert!(!scan.todos.iter().any(|t| t.file.contains("binary.bin")));

        // Structure: readme, tests, languages, tech stack, dependencies.
        assert!(scan.structure.has_readme);
        assert!(scan.structure.has_tests);
        assert_eq!(scan.structure.languages[0], "Rust");
        assert_eq!(scan.structure.languages[1], "TypeScript");
        for label in ["React", "Tauri", "Rust", "Django", "Go"] {
            assert!(
                scan.structure.tech_stack.contains(&label.to_string()),
                "missing tech {label} in {:?}",
                scan.structure.tech_stack
            );
        }
        assert!(scan.structure.tech_stack.len() <= 6);
        for dep in [
            "react",
            "@tauri-apps/api",
            "vite",
            "vitest",
            "serde",
            "tokio",
            "django",
            "requests",
            "flask",
            "echarts",
            "github.com/foo/bar",
        ] {
            assert!(
                scan.structure.dependencies.contains(&dep.to_string()),
                "missing dep {dep} in {:?}",
                scan.structure.dependencies
            );
        }
        assert!(scan.structure.dependencies.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(scan.structure.dependencies.len(), 11);

        // Timestamps and counters.
        assert_eq!(scan.last_modified, Some(2_000_000_000));
        assert_eq!(scan.file_count, scan.structure.file_count);
        assert!(scan.file_count > 15);
        assert!(scan.total_bytes > 0);
    }

    #[test]
    fn detects_infra_and_js_tooling() {
        let dir = fixture();
        let root = dir.path();
        let base = 1_600_000_000;
        write_file(
            root,
            "package.json",
            r#"{"devDependencies":{"vite":"^6","jest":"^29"}}"#,
            base,
        );
        write_file(root, "docker-compose.yml", "services: {}\n", base);
        write_file(root, ".github/workflows/ci.yml", "name: ci\n", base);
        write_file(root, "jest.config.js", "module.exports = {};\n", base);

        let scan = scan_static(root);
        assert!(scan.structure.has_tests);
        for label in ["Vite", "Jest", "Docker", "GitHub Actions"] {
            assert!(
                scan.structure.tech_stack.contains(&label.to_string()),
                "missing tech {label} in {:?}",
                scan.structure.tech_stack
            );
        }
    }

    #[test]
    fn byte_prefilter_matches_regex_on_boundaries_and_unicode_folds() {
        let cases: &[(&str, bool)] = &[
            ("// TODO: clean", true),
            ("// tOdO: clean", true),
            ("fixme\n", true),
            ("hack", true),
            ("TODO_LIST", false),
            ("NOTTODO", false),
            ("todos", false),
            ("hacked", false),
            ("prefix FIXME", true),
            ("// no keywords here", false),
            ("中文注释 nothing", false),
            ("// F\u{0130}XME", false), // U+0130 does not simple-fold to 'i'
            ("// HAC\u{212A}", true),
            ("// 中文注释 TODO", true),
        ];
        let re = todo_re();
        for (text, expected) in cases {
            assert_eq!(re.is_match(text), *expected, "{text:?}");
            // Prefilter may have false positives (word boundaries are checked
            // by the regex), but must never miss a real match.
            assert!(
                !re.is_match(text) || has_todo_keyword(text.as_bytes()),
                "prefilter missed a regex match: {text:?}"
            );
        }
        // Pure ASCII text with no keyword substring skips the regex entirely.
        assert!(!has_todo_keyword(b"// regular source code\n"));
    }

    #[test]
    fn detects_mixed_case_readme() {
        let dir = fixture();
        write_file(dir.path(), "ReadMe.MD", "# Hi\n", 1_600_000_000);
        assert!(scan_static(dir.path()).structure.has_readme);
    }

    #[test]
    fn parallel_scan_keeps_first_300_in_depth_first_order() {
        let dir = fixture();
        for sub in ["a/", "b/c/", "d/", "d/e/", "f/g/h/", ""] {
            for i in 0..60 {
                write_file(
                    dir.path(),
                    &format!("{sub}file{i}.rs"),
                    "// TODO test",
                    1_600_000_000,
                );
            }
        }
        let expected: Vec<_> = walkdir::WalkDir::new(dir.path())
            .into_iter()
            .flatten()
            .filter(|entry| entry.file_type().is_file())
            .take(MAX_TODOS)
            .map(|entry| relative_slash(entry.path(), dir.path()))
            .collect();
        let scan = scan_static(dir.path());
        assert_eq!(scan.file_count, 360);
        assert_eq!(
            scan.todos.into_iter().map(|t| t.file).collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn todo_cap_does_not_stop_file_stats() {
        let dir = fixture();
        let root = dir.path();
        let base = 1_600_000_000;
        write_file(root, "README.md", "# Cap test\n", base);
        for i in 0..8 {
            let content: String = (0..50)
                .map(|j| format!("// TODO line {} item {}\n", i, j))
                .collect();
            write_file(root, &format!("src/f{i}.rs"), &content, base + i);
        }
        let scan = scan_static(root);
        assert_eq!(scan.todos.len(), 300);
        assert_eq!(scan.last_modified, Some((base + 7) as i64));
        assert_eq!(scan.file_count, 9);
    }
}
