use crate::core::discovery::{discover_projects, is_noise_dir};
use crate::core::git::collect_git;
use crate::core::model::{AppConfig, DiscoveredProject, GitInfo, ProjectInfo, ScanProgress, ScanResult};
use crate::core::paths::{
    ensure_cache_dir, normalize_path, scan_cache_path, stable_id, system_drive_warning,
};
use crate::core::static_info::{scan_static, StaticScan};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type CacheMap = HashMap<String, ProjectInfo>;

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
    if let Some(w) = system_drive_warning() {
        warnings.push(w);
    }

    let cache_dir = ensure_cache_dir().unwrap_or_default();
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
    let discovered = discover_projects(&config.roots, &config.ignore);
    on_progress(ScanProgress {
        phase: "collect".into(),
        current: 0,
        total: discovered.len(),
        message: format!("发现 {} 个项目，开始采集", discovered.len()),
    });

    let projects = scan_discovered_with_progress(&discovered, &cache, incremental, Some(&on_progress));

    on_progress(ScanProgress {
        phase: "persist".into(),
        current: discovered.len(),
        total: discovered.len(),
        message: "正在写入缓存…".into(),
    });

    if !cache_dir.as_os_str().is_empty() {
        save_cache(&projects);
    }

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

/// Scan arbitrary roots using the ignore rules from config (does not modify config roots).
pub fn scan_projects(projects: &[DiscoveredProject], incremental: bool) -> ScanResult {
    let started = Instant::now();
    let mut warnings = Vec::new();
    if let Some(w) = system_drive_warning() {
        warnings.push(w);
    }
    let cache_dir = ensure_cache_dir().unwrap_or_default();
    let cache = if incremental { load_cache() } else { CacheMap::new() };
    let result_projects = scan_discovered(projects, &cache, incremental);
    if !cache_dir.as_os_str().is_empty() {
        save_cache(&result_projects);
    }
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

fn scan_discovered(
    discovered: &[DiscoveredProject],
    cache: &CacheMap,
    incremental: bool,
) -> Vec<ProjectInfo> {
    scan_discovered_with_progress(discovered, cache, incremental, None::<&(dyn Fn(ScanProgress) + Sync)>)
}

fn scan_discovered_with_progress<F>(
    discovered: &[DiscoveredProject],
    cache: &CacheMap,
    incremental: bool,
    on_progress: Option<&F>,
) -> Vec<ProjectInfo>
where
    F: Fn(ScanProgress) + Sync + ?Sized,
{
    let now = chrono::Utc::now().timestamp();
    let done = AtomicUsize::new(0);
    let total = discovered.len();
    // Cap collect-phase IPC emissions to ~1 per 40ms on large roots; always
    // emit the first and the final (current == total) progress event.
    const PROGRESS_INTERVAL: Duration = Duration::from_millis(40);
    let last_emit: Mutex<Option<Instant>> = Mutex::new(None);
    let mut projects: Vec<ProjectInfo> = discovered
        .par_iter()
        .map(|d| {
            let info = build_project(d, cache, incremental, now);
            if let Some(cb) = on_progress {
                let current = done.fetch_add(1, Ordering::Relaxed) + 1;
                let should_emit = {
                    let mut last = last_emit.lock().unwrap_or_else(|e| e.into_inner());
                    let due = last.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL);
                    if current == 1 || current == total || due {
                        *last = Some(Instant::now());
                        true
                    } else {
                        false
                    }
                };
                if should_emit {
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
    projects.sort_by(|a, b| a.path.cmp(&b.path));
    projects
}

fn build_project(
    discovered: &DiscoveredProject,
    cache: &CacheMap,
    incremental: bool,
    now: i64,
) -> ProjectInfo {
    let path = normalize_path(&discovered.path);
    let id = stable_id(&path);
    let name = discovered
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());
    let git = collect_git(&discovered.path);

    // Fast metadata-only signature to decide whether file contents need re-reading.
    let quick = quick_signature(&discovered.path);
    let fingerprint = fingerprint_of(&path, &discovered.markers, &git, quick);

    let cached_entry = if incremental {
        cache.get(&id).filter(|old| old.fingerprint == fingerprint)
    } else {
        None
    };

    let (static_data, cached) = match cached_entry {
        Some(old) => (
            StaticScan {
                todos: old.todos.clone(),
                structure: old.structure.clone(),
                last_modified: old.last_modified,
                file_count: old.structure.file_count,
                total_bytes: 0,
            },
            true,
        ),
        None => (scan_static(&discovered.path), false),
    };

    let todo_count = static_data.todos.len();
    ProjectInfo {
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
        error: None,
    }
}

struct QuickSignature {
    file_count: usize,
    total_bytes: u64,
    max_mtime: i64,
}

/// Metadata-only walk used by incremental refresh (no file contents are read).
/// Uses `std::fs::read_dir` directly: on Windows `DirEntry::metadata()` is
/// backed by the directory enumeration data, so skipping WalkDir's per-file
/// `PathBuf` construction avoids a large allocation overhead on big trees.
fn quick_signature(path: &Path) -> QuickSignature {
    let mut sig = QuickSignature {
        file_count: 0,
        total_bytes: 0,
        max_mtime: 0,
    };
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                let name = entry.file_name();
                if !is_noise_dir(&name.to_string_lossy()) {
                    stack.push(entry.path());
                }
            } else if ft.is_file() {
                sig.file_count += 1;
                if let Ok(meta) = entry.metadata() {
                    sig.total_bytes += meta.len();
                    if let Ok(modified) = meta.modified() {
                        if let Ok(ts) = modified.duration_since(std::time::UNIX_EPOCH) {
                            sig.max_mtime = sig.max_mtime.max(ts.as_secs() as i64);
                        }
                    }
                }
            }
        }
    }
    sig
}

fn fingerprint_of(
    path: &str,
    markers: &[String],
    git: &GitInfo,
    quick: QuickSignature,
) -> String {
    format!(
        "v1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        path,
        markers.join(","),
        git.head_hash.as_deref().unwrap_or(""),
        git.dirty_files,
        git.stash_count,
        git.ahead,
        git.behind,
        git.commits_30d,
        git.last_commit_time.unwrap_or(0),
        git.last_commit_message.as_deref().unwrap_or(""),
        quick.file_count,
        quick.total_bytes,
        quick.max_mtime,
    )
}

fn load_cache() -> CacheMap {
    let path = scan_cache_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<CacheMap>(&text).unwrap_or_default(),
        Err(_) => CacheMap::new(),
    }
}

fn save_cache(projects: &[ProjectInfo]) {
    let map: CacheMap = projects
        .iter()
        .map(|p| (p.id.clone(), p.clone()))
        .collect();
    let Ok(text) = serde_json::to_string(&map) else {
        return;
    };
    let path = scan_cache_path();
    // Skip rewriting when nothing changed (common on incremental scans).
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    // Write atomically in the cache dir so an interrupted write never leaves
    // a truncated `scan_cache.json` behind.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("json.tmp-{}-{}", std::process::id(), nanos));
    if std::fs::write(&tmp, &text).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}
