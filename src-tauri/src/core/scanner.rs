use crate::core::discovery::{canonical_path, discover_filtered, ScanFilter};
use crate::core::git::collect_git_with_diagnostic;
use crate::core::model::{AppConfig, DiscoveredProject, ProjectInfo, ScanProgress, ScanResult};
use crate::core::paths::{
    ensure_cache_dir, log_event, normalize_path, scan_cache_path, stable_id, system_drive_warning,
    write_atomic,
};
use crate::core::static_info::inspect_static;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

type CacheMap = HashMap<String, ProjectInfo>;

fn prepare_cache(warnings: &mut Vec<String>) -> PathBuf {
    if let Some(w) = system_drive_warning() {
        warnings.push(w);
    }
    match ensure_cache_dir() {
        Ok(dir) => canonical_path(&dir),
        Err(err) => {
            warnings.push(format!("无法创建扫描缓存目录：{err}"));
            PathBuf::new()
        }
    }
}

/// Scan roots stored in `cache/config.json`.
pub fn scan_with_config(config: &AppConfig, incremental: bool) -> ScanResult {
    scan_with_progress(config, incremental, |_| {})
}

/// Scan roots stored in `cache/config.json`, reporting progress for GUI consumers.
pub fn scan_with_progress<F>(config: &AppConfig, incremental: bool, on_progress: F) -> ScanResult
where
    F: Fn(ScanProgress) + Sync,
{
    let started = Instant::now();
    let mut warnings = Vec::new();
    let cache_dir = prepare_cache(&mut warnings);
    let cache = if incremental {
        load_cache()
    } else {
        CacheMap::new()
    };

    on_progress(ScanProgress {
        phase: "discover".into(),
        current: 0,
        total: 0,
        message: "正在发现项目根目录…".into(),
    });
    let mut filter = ScanFilter::new(&config.ignore);
    filter.exclude_cache(&cache_dir);
    let prior_warnings = warnings.len();
    for root in &config.roots {
        if !Path::new(root).is_dir() {
            warnings.push(format!("无法访问项目根目录，已跳过：{root}"));
        }
    }
    let discovered = discover_filtered(&config.roots, &filter, &mut warnings);
    if warnings.len() > prior_warnings {
        log_event("scan_discovery_incomplete");
    }
    on_progress(ScanProgress {
        phase: "collect".into(),
        current: 0,
        total: discovered.len(),
        message: format!("发现 {} 个项目，开始采集", discovered.len()),
    });

    let projects = scan_discovered_with_progress(&discovered, &cache, &filter, Some(&on_progress));

    on_progress(ScanProgress {
        phase: "persist".into(),
        current: discovered.len(),
        total: discovered.len(),
        message: "正在写入缓存…".into(),
    });

    save_cache(&projects, &cache, &cache_dir, &mut warnings);

    let reused_count = projects.iter().filter(|p| p.cached).count();
    ScanResult {
        projects,
        root_count: config.roots.len(),
        incremental,
        reused_count,
        duration_ms: started.elapsed().as_millis() as u64,
        cache_dir: normalize_path(&cache_dir),
        warnings,
    }
}

/// Scan an already discovered set of projects without changing configured roots.
pub fn scan_projects(projects: &[DiscoveredProject], incremental: bool) -> ScanResult {
    let started = Instant::now();
    let mut warnings = Vec::new();
    let cache_dir = prepare_cache(&mut warnings);
    let cache = if incremental {
        load_cache()
    } else {
        CacheMap::new()
    };
    let mut filter = ScanFilter::default();
    filter.exclude_cache(&cache_dir);
    let result_projects =
        scan_discovered_with_progress(projects, &cache, &filter, None::<&fn(ScanProgress)>);
    save_cache(&result_projects, &cache, &cache_dir, &mut warnings);
    let reused_count = result_projects.iter().filter(|p| p.cached).count();
    ScanResult {
        projects: result_projects,
        root_count: 0,
        incremental,
        reused_count,
        duration_ms: started.elapsed().as_millis() as u64,
        cache_dir: normalize_path(&cache_dir),
        warnings,
    }
}

fn scan_discovered_with_progress<F>(
    discovered: &[DiscoveredProject],
    cache: &CacheMap,
    filter: &ScanFilter,
    on_progress: Option<&F>,
) -> Vec<ProjectInfo>
where
    F: Fn(ScanProgress) + Sync + ?Sized,
{
    let now = time::UtcDateTime::now().unix_timestamp();
    let total = discovered.len();
    // Cap collect-phase IPC emissions to ~1 per 40ms on large roots; always
    // emit the first and the final (current == total) progress event.
    const PROGRESS_INTERVAL: Duration = Duration::from_millis(40);
    let progress = Mutex::new((0usize, None::<Instant>));
    // Log each category once per scan, even if every repository has the
    // same issue (for example, when Git is unavailable).
    let issues = Mutex::new(BTreeSet::new());
    let mut projects: Vec<ProjectInfo> = discovered
        .par_iter()
        .map(|d| {
            let (info, diagnostics) = collect_project(d, cache, filter, now);
            if !diagnostics.is_empty() {
                issues
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend(diagnostics);
            }
            if let Some(cb) = on_progress {
                // Serialize the counter and notification, so a delayed worker cannot
                // report a smaller count after the final event has been delivered.
                let mut state = progress.lock().unwrap_or_else(|e| e.into_inner());
                state.0 += 1;
                let current = state.0;
                let due = state.1.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL);
                if current == 1 || current == total || due {
                    state.1 = Some(Instant::now());
                    cb(ScanProgress {
                        phase: "collect".into(),
                        current,
                        total,
                        message: format!("正在采集 {}（{}/{}）", info.name, current, total),
                    });
                }
            }
            info
        })
        .collect();
    for issue in issues.into_inner().unwrap_or_else(|e| e.into_inner()) {
        log_event(issue);
    }
    projects.sort_by(|a, b| a.path.cmp(&b.path));
    projects
}

fn collect_project(
    discovered: &DiscoveredProject,
    cache: &CacheMap,
    filter: &ScanFilter,
    now: i64,
) -> (ProjectInfo, Vec<&'static str>) {
    let path = normalize_path(&discovered.path);
    let id = stable_id(&path);
    let name = discovered
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());
    let ((git, git_issue), (static_data, fingerprint, cached, static_issues)) = rayon::join(
        || {
            let marker_path = discovered.path.join(".git");
            if !filter.excludes(&marker_path)
                && (discovered.markers.iter().any(|marker| marker == ".git")
                    || std::fs::symlink_metadata(marker_path)
                        .is_ok_and(|m| m.is_file() || m.is_dir()))
            {
                collect_git_with_diagnostic(&discovered.path)
            } else {
                Default::default()
            }
        },
        || {
            inspect_static(
                &discovered.path,
                filter,
                cache
                    .get(&id)
                    .filter(|old| old.path == path && old.id == id),
            )
        },
    );

    let mut diagnostics = Vec::new();
    let mut messages = Vec::new();
    if let Some(reason) = git_issue {
        diagnostics.push("scan_git_incomplete");
        messages.push(reason);
    }
    if static_issues.manifest {
        diagnostics.push("scan_manifest_incomplete");
        messages.push("部分项目清单无法读取、格式异常或超过 1 MiB");
    }
    if static_issues.files {
        diagnostics.push("scan_files_incomplete");
        messages.push("部分文件或目录读取失败");
    }
    let todo_count = static_data.todos.len();
    let project = ProjectInfo {
        id,
        name,
        path,
        markers: discovered.markers.clone(),
        git,
        todos: static_data.todos,
        todo_count,
        structure: static_data.structure,
        last_modified: static_data.last_modified,
        fingerprint,
        cached,
        scanned_at: now,
        error: (!messages.is_empty()).then(|| messages.join("；")),
    };
    (project, diagnostics)
}

fn load_cache() -> CacheMap {
    let path = scan_cache_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<CacheMap>(&text).unwrap_or_else(|_| {
            log_event("scan_cache_invalid");
            CacheMap::new()
        }),
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                log_event("scan_cache_read_failed");
            }
            CacheMap::new()
        }
    }
}

fn unchanged(projects: &[ProjectInfo], previous: &CacheMap) -> bool {
    projects.len() == previous.len()
        && projects.iter().all(|p| {
            p.cached
                && previous.get(&p.id).is_some_and(|old| {
                    p.git == old.git
                        && p.markers == old.markers
                        && p.path == old.path
                        && p.error == old.error
                })
        })
}

fn save_cache(
    projects: &[ProjectInfo],
    previous: &CacheMap,
    dir: &Path,
    warnings: &mut Vec<String>,
) {
    // Only cached and scanned_at change on an otherwise identical refresh.
    if dir.as_os_str().is_empty() || (!previous.is_empty() && unchanged(projects, previous)) {
        return;
    }
    let map: BTreeMap<_, _> = projects.iter().map(|p| (&p.id, p)).collect();
    let written = serde_json::to_vec(&map)
        .map_err(std::io::Error::other)
        .and_then(|bytes| write_atomic(&dir.join("scan_cache.json"), &bytes));
    if let Err(err) = written {
        log_event("scan_cache_write_failed");
        warnings.push(format!("扫描结果已生成，但无法保存增量缓存：{err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::discovery::discover_projects;
    use crate::core::model::IgnoreConfig;
    use std::fs;
    use std::time::UNIX_EPOCH;

    fn build_project(
        discovered: &DiscoveredProject,
        cache: &CacheMap,
        filter: &ScanFilter,
        now: i64,
    ) -> ProjectInfo {
        collect_project(discovered, cache, filter, now).0
    }

    #[test]
    fn cache_writes_report_failure_and_leave_the_target_intact() {
        let root = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = root.path().join("scan_cache.json");
        fs::create_dir(&path).unwrap();
        let mut warnings = vec![];
        save_cache(&[], &CacheMap::new(), root.path(), &mut warnings);
        assert_eq!(warnings.len(), 1);
        assert!(path.is_dir());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn parallel_progress_is_monotonic_and_reports_completion() {
        let temp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        for n in 0..32 {
            let dir = temp.path().join(n.to_string());
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("README.md"), "# test").unwrap();
        }
        let discovered =
            discover_projects(&[normalize_path(temp.path())], &IgnoreConfig::default());
        let events = Mutex::new(Vec::new());
        let collect = |p: ScanProgress| events.lock().unwrap().push(p.current);
        let projects = scan_discovered_with_progress(
            &discovered,
            &CacheMap::new(),
            &ScanFilter::default(),
            Some(&collect),
        );
        let events = events.into_inner().unwrap();
        assert_eq!(projects.len(), 32);
        assert_eq!(events.first(), Some(&1));
        assert_eq!(events.last(), Some(&32));
        assert!(events.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn ignores_inside_a_project_affect_todos_manifests_and_cache() {
        let tmp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("tests")).unwrap();
        fs::write(root.join("tests/a.ts"), "// TODO ignored test").unwrap();
        fs::write(root.join("main.rs"), "// TODO keep").unwrap();
        fs::write(root.join("README.md"), "TODO ignored").unwrap();
        let manifest = root.join("package.json");
        fs::write(&manifest, r#"{"dependencies":{"react":"18"}}"#).unwrap();
        let roots = [normalize_path(root)];
        let discovered = discover_projects(&roots, &IgnoreConfig::default());
        let first = build_project(&discovered[0], &CacheMap::new(), &ScanFilter::default(), 1);
        assert_eq!(first.todo_count, 3);
        assert!(first.structure.has_readme && first.structure.has_tests);
        assert_eq!(first.structure.dependencies, ["react"]);
        let previous = CacheMap::from([(first.id.clone(), first)]);
        let filter = ScanFilter::new(&IgnoreConfig {
            names: vec!["TESTS".to_string(), "readme.md".to_string()],
            paths: vec![normalize_path(&manifest)],
        });
        let second = build_project(&discovered[0], &previous, &filter, 2);
        assert!(!second.cached);
        assert_eq!(second.todo_count, 1);
        assert_eq!(second.structure.file_count, 1);
        assert!(!second.structure.has_readme && !second.structure.has_tests);
        assert!(second.structure.dependencies.is_empty());
        let previous = CacheMap::from([(second.id.clone(), second)]);
        fs::write(root.join("tests/a.ts"), "// TODO skipped after edit").unwrap();
        assert!(build_project(&discovered[0], &previous, &filter, 3).cached);
    }

    #[test]
    fn refresh_corrects_cached_test_detection_without_file_changes() {
        use crate::core::model::{ProjectStatus, RuleConfig};
        use crate::core::rules::assess;

        let tmp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        fs::write(tmp.path().join("README.md"), "demo").unwrap();
        fs::write(tmp.path().join("latest.json"), "{}").unwrap();
        let roots = [normalize_path(tmp.path())];
        let discovered = discover_projects(&roots, &IgnoreConfig::default());
        let scan =
            |cache: &CacheMap| build_project(&discovered[0], cache, &ScanFilter::default(), 1);
        let mut old = scan(&CacheMap::new());
        old.structure.has_tests = true;
        let corrected = scan(&CacheMap::from([(old.id.clone(), old)]));
        assert!(!corrected.cached);
        assert!(!corrected.structure.has_tests);
        let rules = RuleConfig::default();
        let assessment = assess(&corrected, &rules, 3);
        assert_eq!(assessment.status, ProjectStatus::Attention);
        assert!(assessment.reasons.iter().any(|s| s == "缺少测试"));
        let without_check = RuleConfig {
            check_tests: false,
            ..rules
        };
        assert_eq!(
            assess(&corrected, &without_check, 3).status,
            ProjectStatus::Active
        );
        assert!(scan(&CacheMap::from([(corrected.id.clone(), corrected)])).cached);
    }

    #[test]
    fn incomplete_projects_report_safe_diagnostics_and_retry() {
        let tmp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = tmp.path();
        let manifest = path.join("package.json");
        fs::write(&manifest, "{invalid").unwrap();
        let discovered = discover_projects(&[normalize_path(path)], &IgnoreConfig::default());
        let scan =
            |cache: &CacheMap| build_project(&discovered[0], cache, &ScanFilter::default(), 1);
        let invalid = scan(&CacheMap::new());
        assert!(invalid.error.as_deref().unwrap().contains("清单"));
        let cache = CacheMap::from([(invalid.id.clone(), invalid)]);
        assert!(!scan(&cache).cached);
        fs::write(&manifest, vec![b' '; 1024 * 1024 + 1]).unwrap();
        fs::write(path.join(".git"), "invalid git link").unwrap();
        let with_git = discover_projects(&[normalize_path(path)], &IgnoreConfig::default());
        let (partial, diagnostics) =
            collect_project(&with_git[0], &cache, &ScanFilter::default(), 1);
        let issue = partial.error.as_deref().unwrap();
        assert!(issue.contains("清单") && issue.contains("Git"));
        assert!(!issue.contains(&partial.path));
        assert_eq!(
            diagnostics,
            ["scan_git_incomplete", "scan_manifest_incomplete"]
        );
        fs::write(&manifest, "{}").unwrap();
        let skip_git = ScanFilter::new(&IgnoreConfig {
            names: vec![".git".into()],
            paths: vec![],
        });
        let recovered = build_project(&with_git[0], &cache, &skip_git, 2);
        assert!(recovered.error.is_none());
        let missing = DiscoveredProject {
            path: path.join("gone"),
            markers: vec![],
        };
        let inaccessible = build_project(&missing, &cache, &skip_git, 2);
        assert!(inaccessible.error.as_deref().unwrap().contains("目录"));
    }

    #[test]
    fn preserved_size_and_time_still_invalidate_todos_and_manifests() {
        let tmp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = tmp.path();
        let write = |name: &str, content: &str| {
            let target = path.join(name);
            fs::write(&target, content).unwrap();
            fs::File::options()
                .write(true)
                .open(target)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
                .unwrap();
        };
        write("go.mod", "require foo v1.0.0");
        write("main.go", "// TODO one");
        let discovered = discover_projects(&[normalize_path(path)], &IgnoreConfig::default());
        let scan =
            |cache: &CacheMap| build_project(&discovered[0], cache, &ScanFilter::default(), 1);
        let first = scan(&CacheMap::new());
        let cache = CacheMap::from([(first.id.clone(), first)]);
        assert!(scan(&cache).cached);
        write("main.go", "// TODO two");
        let second = scan(&cache);
        assert!(!second.cached);
        assert_ne!(second.fingerprint, cache[&second.id].fingerprint);
        assert_eq!(second.todos[0].content, "// TODO two");
        let cache = CacheMap::from([(second.id.clone(), second)]);
        assert!(scan(&cache).cached);
        write("go.mod", "require bar v1.0.0");
        let third = scan(&cache);
        assert!(!third.cached);
        assert_eq!(third.structure.dependencies, ["bar"]);
        let mut damaged = third.clone();
        damaged.todos.clear();
        let restored = scan(&CacheMap::from([(damaged.id.clone(), damaged)]));
        assert!(!restored.cached);
        assert_eq!(restored.todos, third.todos);
    }

    #[test]
    fn capped_todos_validate_only_the_relevant_source_batches() {
        let tmp = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = tmp.path();
        fs::write(path.join("README.md"), "demo").unwrap();
        for i in 0..135 {
            fs::write(path.join(format!("file{i}.rs")), "// TODO item\n".repeat(5)).unwrap();
        }
        let discovered = discover_projects(&[normalize_path(path)], &IgnoreConfig::default());
        let scan =
            |cache: &CacheMap| build_project(&discovered[0], cache, &ScanFilter::default(), 1);
        let first = scan(&CacheMap::new());
        assert_eq!(first.todo_count, 300);
        let early = path.join(&first.todos[0].file);
        let cache = CacheMap::from([(first.id.clone(), first)]);
        assert!(scan(&cache).cached);
        let modified = fs::metadata(&early).unwrap().modified().unwrap();
        fs::write(&early, "// done item\n".repeat(5)).unwrap();
        fs::File::options()
            .write(true)
            .open(early)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let second = scan(&cache);
        assert!(!second.cached);
        assert_eq!(second.todo_count, 300);
        assert_ne!(second.todos[0].file, cache[&second.id].todos[0].file);
        assert!(scan(&CacheMap::from([(second.id.clone(), second)])).cached);
    }

    #[test]
    fn refresh_detects_renames_equal_sizes_and_excludes_its_own_cache() {
        let root = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = root.path();
        let cache_dir = path.join("cache");
        fs::create_dir(&cache_dir).unwrap();
        fs::write(path.join("README.md"), "demo").unwrap();
        let file = path.join("main.rs");
        fs::write(&file, "// TODO one").unwrap();
        let set_time = |offset: u64| {
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_nanos(1_600_000_000_000_000_000 + offset))
                .unwrap();
        };
        set_time(0);
        let discovered = discover_projects(&[normalize_path(path)], &IgnoreConfig::default());
        let mut filter = ScanFilter::default();
        filter.exclude_cache(&cache_dir);
        let scan = |cache: &CacheMap, now| build_project(&discovered[0], cache, &filter, now);
        let first = scan(&CacheMap::new(), 1);
        let cache = CacheMap::from([(first.id.clone(), first)]);
        fs::write(cache_dir.join("scan_cache.json"), "TODO ignored").unwrap();
        let mut second = scan(&cache, 2);
        assert!(second.cached);
        assert_eq!(second.scanned_at, 2);
        assert_eq!(second.todo_count, 1);
        assert!(unchanged(std::slice::from_ref(&second), &cache));
        assert!(!unchanged(&[], &cache));
        second.git.dirty_files = 1;
        assert!(!unchanged(&[second], &cache));

        fs::write(&file, "// TODO two").unwrap();
        set_time(1_000_000);
        let edited = scan(&cache, 3);
        assert!(!edited.cached);
        assert_eq!(edited.todos[0].content, "// TODO two");
        let cache = CacheMap::from([(edited.id.clone(), edited)]);
        fs::rename(&file, path.join("renamed.ts")).unwrap();
        let renamed = scan(&cache, 4);
        assert!(!renamed.cached);
        assert_eq!(renamed.todos[0].file, "renamed.ts");
        assert_eq!(renamed.structure.languages, ["TypeScript"]);
    }
}
