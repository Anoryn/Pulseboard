use crate::core::model::{DiscoveredProject, IgnoreConfig};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Directories that never contain discoverable projects.
const NOISE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "vendor",
    "dist",
    "build",
    "target",
    "out",
    "bin",
    "obj",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    "coverage",
    ".cache",
    ".idea",
    ".vscode",
    "AppData",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    "Pods",
    "DerivedData",
    "cmake-build-debug",
    "cmake-build-release",
];

/// Exact project marker names (recorded in canonical form).
const EXACT_MARKERS: &[&str] = &[
    ".git",
    "package.json",
    "pyproject.toml",
    "Cargo.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "CMakeLists.txt",
    "Makefile",
    "requirements.txt",
    "setup.py",
    "composer.json",
    "Gemfile",
    "mix.exs",
    "pubspec.yaml",
    "deno.json",
    "Pipfile",
    "flake.nix",
    "build.zig",
];

/// README variants, matched case-insensitively.
const README_MARKERS: &[&str] = &["README", "README.md", "README.rst", "README.txt"];

pub(crate) fn is_noise_dir(name: &str) -> bool {
    name.starts_with('.')
        || NOISE_DIRS
            .iter()
            .any(|noise| noise.eq_ignore_ascii_case(name))
}

/// Canonical absolute path without the Windows `\\?\` verbatim prefix.
fn canonical_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let cleaned: PathBuf = abs.components().collect();
    let canon = std::fs::canonicalize(&cleaned).unwrap_or(cleaned);
    let text = canon.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    if let Some(rest) = text.strip_prefix(r"\\UNC\") {
        PathBuf::from(format!(r"\\{}", rest))
    } else {
        PathBuf::from(text)
    }
}

/// Case-insensitive, slash-normalized key for dedup and deterministic sorting.
fn key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn is_at_or_inside(path_key: &str, ancestor_key: &str) -> bool {
    if path_key == ancestor_key {
        return true;
    }
    let prefix = if ancestor_key.ends_with('/') {
        ancestor_key.to_string()
    } else {
        format!("{}/", ancestor_key)
    };
    path_key.starts_with(&prefix)
}

/// Inspect a single directory's entries only; never reads file contents.
fn detect_markers(dir: &Path) -> Vec<String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut markers = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let lower = name.to_lowercase();
        let marker = if let Some(canonical) = README_MARKERS
            .iter()
            .find(|m| m.eq_ignore_ascii_case(&lower))
        {
            (*canonical).to_string()
        } else if lower.ends_with(".csproj") || lower.ends_with(".sln") {
            name.to_string()
        } else if let Some(canonical) = EXACT_MARKERS
            .iter()
            .find(|m| m.eq_ignore_ascii_case(&lower))
        {
            (*canonical).to_string()
        } else {
            continue;
        };
        markers.push(marker);
    }
    markers.sort();
    markers.dedup();
    markers
}

/// Recursively discover project roots under `roots`.
///
/// Read-only: only directory entries are inspected; symlinks are not followed.
/// The outermost project wins, results are deduplicated by canonical path and
/// sorted deterministically.
pub fn discover_projects(roots: &[String], ignores: &IgnoreConfig) -> Vec<DiscoveredProject> {
    let ignored_paths: HashSet<String> = ignores
        .paths
        .iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| key(&canonical_path(Path::new(p))))
        .collect();
    let ignored_names: HashSet<String> = ignores
        .names
        .iter()
        .filter(|n| !n.trim().is_empty())
        .map(|n| n.to_lowercase())
        .collect();

    // Process ancestors before descendants so nested roots are skipped cleanly.
    let mut root_dirs: Vec<PathBuf> = roots
        .iter()
        .map(|r| PathBuf::from(r))
        .filter(|p| {
            !std::fs::symlink_metadata(p)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
        })
        .map(|p| canonical_path(&p))
        .filter(|p| p.is_dir())
        .collect();
    root_dirs.sort_by(|a, b| {
        a.components()
            .count()
            .cmp(&b.components().count())
            .then_with(|| key(a).cmp(&key(b)))
    });
    root_dirs.dedup_by(|a, b| key(a) == key(b));

    let mut found: BTreeMap<String, DiscoveredProject> = BTreeMap::new();
    let mut project_keys: Vec<String> = Vec::new();

    for root in root_dirs {
        let root_key = key(&root);
        if ignored_paths.contains(&root_key) {
            continue;
        }
        if let Some(name) = root.file_name().and_then(|n| n.to_str()) {
            if ignored_names.contains(&name.to_lowercase()) {
                continue;
            }
        }
        // Skip a root that lies inside an already discovered project subtree.
        if project_keys
            .iter()
            .any(|pk| is_at_or_inside(&root_key, pk))
        {
            continue;
        }

        let mut it = WalkDir::new(&root).follow_links(false).into_iter();
        while let Some(entry_result) = it.next() {
            let entry = match entry_result {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            if !entry.file_type().is_dir() {
                continue;
            }
            let dir = entry.path();
            if entry.depth() > 0 {
                let name = match dir.file_name().and_then(|n| n.to_str()) {
                    Some(name) => name,
                    None => continue,
                };
                if is_noise_dir(name)
                    || ignored_names.contains(&name.to_lowercase())
                    || (!ignored_paths.is_empty()
                        && ignored_paths.contains(&key(&canonical_path(dir))))
                {
                    it.skip_current_dir();
                    continue;
                }
            }

            let markers = detect_markers(dir);
            if markers.is_empty() {
                continue;
            }
            let canonical = canonical_path(dir);
            let k = key(&canonical);
            if !found.contains_key(&k) {
                found.insert(
                    k.clone(),
                    DiscoveredProject {
                        path: canonical,
                        markers,
                    },
                );
                project_keys.push(k);
            }
            // Stop descending: keep the outermost project only.
            it.skip_current_dir();
        }
    }

    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    extern crate self as pulseboard_core;

    use super::discover_projects;
    use crate::core::model::IgnoreConfig;
    use std::fs;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    fn temp_root() -> TempDir {
        let cache = pulseboard_core::core::paths::ensure_cache_dir().expect("cache dir");
        tempfile::Builder::new()
            .prefix("pb-discovery-")
            .tempdir_in(cache)
            .expect("tempdir")
    }

    fn make_file(base: &Path, rel: &str) -> PathBuf {
        let path = base.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, b"").expect("write marker");
        path
    }

    fn make_dir(base: &Path, rel: &str) -> PathBuf {
        let path = base.join(rel);
        fs::create_dir_all(&path).expect("create dir");
        path
    }

    fn s(path: &Path) -> String {
        path.to_string_lossy().to_string()
    }

    fn sorted_paths(projects: &[crate::core::model::DiscoveredProject]) -> Vec<String> {
        let mut paths: Vec<String> = projects.iter().map(|p| s(&p.path)).collect();
        paths.sort();
        paths
    }

    #[test]
    fn detects_basic_projects_and_readme_variants() {
        let tmp = temp_root();
        let base = tmp.path();

        let git_proj = make_dir(base, "alpha");
        make_dir(&git_proj, ".git");
        let readme_proj = make_dir(base, "beta");
        make_file(&readme_proj, "readme.md");
        let cargo_proj = make_dir(base, "gamma");
        make_file(&cargo_proj, "Cargo.toml");
        let csproj_proj = make_dir(base, "delta");
        make_file(&csproj_proj, "App.csproj");
        make_dir(base, "plain/empty");

        let projects = discover_projects(&[s(base)], &IgnoreConfig::default());
        let paths = sorted_paths(&projects);
        assert_eq!(
            paths,
            vec![s(&git_proj), s(&readme_proj), s(&csproj_proj), s(&cargo_proj)]
        );

        let by_path: std::collections::HashMap<_, _> =
            projects.iter().map(|p| (s(&p.path), p.markers.clone())).collect();
        assert_eq!(by_path[&s(&git_proj)], vec![".git"]);
        assert_eq!(by_path[&s(&readme_proj)], vec!["README.md"]);
        assert_eq!(by_path[&s(&cargo_proj)], vec!["Cargo.toml"]);
        assert_eq!(by_path[&s(&csproj_proj)], vec!["App.csproj"]);
    }

    #[test]
    fn nested_projects_keep_outermost() {
        let tmp = temp_root();
        let base = tmp.path();
        let outer = make_dir(base, "outer");
        make_dir(&outer, ".git");
        make_file(&outer, "packages/inner/package.json");
        make_file(&outer, "packages/inner/deep/README.rst");

        let projects = discover_projects(&[s(base)], &IgnoreConfig::default());
        assert_eq!(projects.len(), 1);
        assert_eq!(s(&projects[0].path), s(&outer));
        assert_eq!(projects[0].markers, vec![".git"]);
    }

    #[test]
    fn skips_noise_and_hidden_directories() {
        let tmp = temp_root();
        let base = tmp.path();
        let app = make_dir(base, "app");
        make_dir(&app, ".git");
        make_file(&app, ".git/HEAD");
        make_file(&app, "node_modules/lib/package.json");
        make_file(&app, "dist/README.md");
        make_file(&app, "target/debug/Cargo.toml");
        make_file(&app, "src/.hidden/package.json");
        make_file(&app, "src/main.rs");

        let projects = discover_projects(&[s(base)], &IgnoreConfig::default());
        assert_eq!(projects.len(), 1);
        assert_eq!(s(&projects[0].path), s(&app));
        assert_eq!(projects[0].markers, vec![".git"]);
    }

    #[test]
    fn ignores_paths_and_names() {
        let tmp = temp_root();
        let base = tmp.path();
        let keep = make_dir(base, "keep");
        make_file(&keep, "Cargo.toml");
        let by_name = make_dir(base, "sandbox");
        make_file(&by_name, "package.json");
        let by_parent_name = make_dir(base, "blocked_parent/nested");
        make_file(&by_parent_name, "package.json");
        let by_path = make_dir(base, "skip-me");
        make_file(&by_path, "pyproject.toml");

        let ignores = IgnoreConfig {
            paths: vec![s(&by_path)],
            names: vec!["sandbox".to_string(), "blocked_parent".to_string()],
        };
        let projects = discover_projects(&[s(base)], &ignores);
        assert_eq!(projects.len(), 1);
        assert_eq!(s(&projects[0].path), s(&keep));
    }

    #[test]
    fn deduplicates_overlapping_roots_and_skips_root_inside_project() {
        let tmp = temp_root();
        let base = tmp.path();
        let alpha = make_dir(base, "alpha");
        make_dir(&alpha, ".git");
        make_dir(&alpha, "src/deep");
        let beta = make_dir(base, "beta");
        make_file(&beta, "package.json");

        // Deliberately put a child root before its parent, and repeat roots.
        let roots = vec![
            s(&alpha.join("src/deep")),
            s(&alpha),
            s(base),
            s(base),
            s(&beta),
            s(&alpha.join("src")),
        ];
        let projects = discover_projects(&roots, &IgnoreConfig::default());
        assert_eq!(sorted_paths(&projects), vec![s(&alpha), s(&beta)]);
    }

    #[test]
    fn nonexistent_root_is_silently_skipped() {
        let tmp = temp_root();
        let missing = tmp.path().join("does-not-exist");
        let exists = make_dir(tmp.path(), "exists");
        make_file(&exists, "go.mod");

        let projects = discover_projects(&[s(&missing), s(&exists)], &IgnoreConfig::default());
        assert_eq!(projects.len(), 1);
        assert_eq!(s(&projects[0].path), s(&exists));
        assert_eq!(projects[0].markers, vec!["go.mod"]);
    }
}
