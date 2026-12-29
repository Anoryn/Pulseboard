#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(feature = "gui")]

use pulseboard_core::core::ai::{
    ai_status, cleanup_on_exit, ensure_server, stop_server, stream_project, validate_config,
    AnalysisControl,
};
use pulseboard_core::core::db::Database;
use pulseboard_core::core::git::recent_commits;
use pulseboard_core::core::model::{
    AiAnalysis, AiConfig, AiStatus, AppConfig, CommitItem, DashboardData, RuleConfig, ScanProgress,
    UpdateInfo,
};
use pulseboard_core::core::paths::{
    begin_scan, cache_dir, ensure_cache_dir, load_config, log_event, normalize_path, read_config,
    rules_path, system_drive_warning, valid_interval, ConfigEdit,
};
use pulseboard_core::core::rules::{assess_owned, read_rules_from, save_rules};
use pulseboard_core::core::scanner::scan_with_progress;
use pulseboard_core::core::update::{check_for_update, UpdateCache};
use pulseboard_core::TodoItem;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri::{Emitter, Window};
use tauri_plugin_dialog::DialogExt;

mod editor;
mod window_state;

// File locks, SQLite busy waits, Git and model calls must stay off the UI thread.
// Persist only the operation name, never a rejected payload or a native error.
async fn run_command<T: Send + 'static>(
    failure: &'static str,
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| e.to_string())
        .and_then(|result| result)
        .inspect_err(|_| log_event(failure))
}

fn current_rules() -> Result<RuleConfig, String> {
    read_rules_from(&rules_path()).map_err(|e| format!("无法读取规则：{e}"))
}

fn same_scan_settings(left: &AppConfig, right: &AppConfig) -> bool {
    left.roots == right.roots && left.ignore == right.ignore
}

fn build_dashboard(scan: Option<(&Window, bool)>) -> Result<DashboardData, String> {
    let (mut config, corrected) = read_config().map_err(|e| format!("无法读取配置：{e}"))?;
    let rules = current_rules()?;
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let mut warnings = Vec::new();
    if corrected {
        warnings.push("刷新间隔超出范围，已临时调整".into());
    }
    let mut scan_duration_ms = 0;
    let mut incremental = true;
    let (mut projects, last_scan_at) = if let Some((window, full)) = scan {
        let emit = |p: ScanProgress| {
            let _ = window.emit("scan-progress", p);
        };
        let result = scan_with_progress(&config, !full, emit);
        // A CLI edit or a settings save can change the roots while scanning.
        // A pending refresh will collect a new snapshot with the new settings.
        if !same_scan_settings(&config, &load_config()?) {
            return Err("配置已变化，请刷新后重试".into());
        }
        scan_duration_ms = result.duration_ms;
        incremental = result.incremental;
        warnings.extend(result.warnings);
        let projects = assess_owned(
            result.projects,
            &rules,
            time::UtcDateTime::now().unix_timestamp(),
        );
        db.save_dashboard(&projects).map_err(|e| e.to_string())?;
        emit(ScanProgress {
            phase: "done".into(),
            current: projects.len(),
            total: projects.len(),
            message: format!(
                "扫描完成：{} 个项目，耗时 {}ms",
                projects.len(),
                scan_duration_ms
            ),
        });
        (projects, db.last_scan_at().map_err(|e| e.to_string())?)
    } else {
        warnings.extend(system_drive_warning());
        let (snapshot, last_scan, skipped) = db.read_snapshot().map_err(|e| e.to_string())?;
        if skipped != 0 {
            warnings.push(format!("部分项目快照损坏，已跳过 {skipped} 项"));
            log_event("snapshot_rows_skipped");
        }
        let projects = assess_owned(
            snapshot.into_iter().map(|d| d.project),
            &rules,
            time::UtcDateTime::now().unix_timestamp(),
        );
        (projects, last_scan)
    };
    config.rules = rules.clone();
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    // SQLite and CLI results keep the full TODO list. IPC sends a preview.
    for item in &mut projects {
        let name = item.project.display_name();
        if name != item.project.name {
            item.project.name = name.to_owned();
        }
        item.project.todos.truncate(30);
    }
    Ok(DashboardData {
        projects,
        config,
        rules,
        cache_dir: normalize_path(&cache_dir()),
        warnings,
        last_scan_at,
        scan_duration_ms,
        incremental,
    })
}

#[tauri::command]
async fn get_dashboard() -> Result<DashboardData, String> {
    run_command("get_dashboard_failed", || build_dashboard(None)).await
}

#[tauri::command]
async fn scan_projects_cmd(window: Window, full: bool) -> Result<DashboardData, String> {
    run_command("scan_projects_failed", move || {
        let _guard = begin_scan()?;
        build_dashboard(Some((&window, full)))
    })
    .await
}

fn apply_settings(
    current: &mut AppConfig,
    config: AppConfig,
    previous: Option<&AppConfig>,
) -> Result<(), String> {
    if !valid_interval(config.refresh_interval_sec) {
        return Err("刷新间隔必须为 0 或 10 到 86400 秒".into());
    }
    if previous.is_some_and(|old| {
        !same_scan_settings(old, current)
            || old.refresh_interval_sec != current.refresh_interval_sec
    }) {
        return Err("配置已变化，请刷新后重试".into());
    }
    current.roots = config.roots;
    current.ignore = config.ignore;
    current.refresh_interval_sec = config.refresh_interval_sec;
    Ok(())
}

#[tauri::command]
async fn update_config(
    config: AppConfig,
    previous: Option<AppConfig>,
) -> Result<AppConfig, String> {
    run_command("update_config_failed", move || {
        let mut edit = ConfigEdit::begin()?;
        apply_settings(&mut edit.config, config, previous.as_ref())?;
        edit.config.rules = current_rules()?;
        let db = Database::open_default().map_err(|e| e.to_string())?;
        let notes = db.load_notes().map_err(|e| e.to_string())?;
        edit.save()?;
        edit.config.notes = notes;
        Ok(edit.config)
    })
    .await
}

#[tauri::command]
async fn update_rules(rules: RuleConfig) -> Result<RuleConfig, String> {
    run_command("update_rules_failed", move || {
        let mut edit = ConfigEdit::begin()?;
        current_rules()?;
        save_rules(&rules).map_err(|e| e.to_string())?;
        let saved = current_rules()?;
        // rules.json is authoritative. A conflict in the legacy mirror must
        // never roll back the user's edits or overwrite an external change.
        edit.config.rules = saved.clone();
        if edit.save().is_err() {
            log_event("rules_mirror_failed");
        }
        Ok(saved)
    })
    .await
}

#[tauri::command]
async fn reveal_in_explorer(path: String) -> Result<(), String> {
    run_command("reveal_failed", move || editor::reveal_in_explorer(&path)).await
}

#[tauri::command]
async fn pick_project_folder(window: Window) -> Result<Option<String>, String> {
    run_command("pick_folder_failed", move || {
        Ok(window
            .dialog()
            .file()
            .set_title("选择项目根目录")
            .blocking_pick_folder()
            .map(|folder| folder.to_string()))
    })
    .await
}

#[tauri::command]
async fn get_project_todos(
    project_id: String,
    fingerprint: String,
) -> Result<Vec<TodoItem>, String> {
    run_command("get_todos_failed", move || {
        let db = Database::open_default().map_err(|e| e.to_string())?;
        db.load_todos(&project_id, &fingerprint)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "项目快照已变化或不完整，请刷新后重试".to_string())
    })
    .await
}

#[tauri::command]
async fn get_recent_commits(path: String, limit: Option<usize>) -> Result<Vec<CommitItem>, String> {
    run_command("get_commits_failed", move || {
        let target = Path::new(&path);
        if !target.exists() {
            return Err("项目目录不存在".into());
        }
        Ok(recent_commits(target, limit.unwrap_or(12).clamp(1, 50)))
    })
    .await
}

#[tauri::command]
async fn save_note(project_id: String, content: String) -> Result<(), String> {
    run_command("save_note_failed", move || {
        if content.chars().count() > 20_000 {
            return Err("备注内容不能超过 20000 个字符".to_string());
        }
        Database::open_default()
            .and_then(|db| db.save_note(&project_id, &content))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn open_todo(project_path: String, file: String, line: usize) -> Result<(), String> {
    run_command("open_todo_failed", move || {
        editor::open_todo(&project_path, &file, line)
    })
    .await
}

#[tauri::command]
async fn get_ai_status() -> Result<AiStatus, String> {
    run_command("get_ai_status_failed", || Ok(ai_status(&load_config()?.ai))).await
}

#[tauri::command]
async fn start_ai_model() -> Result<AiStatus, String> {
    run_command("start_ai_failed", || ensure_server(&load_config()?.ai)).await
}

#[tauri::command]
async fn stop_ai_model() -> Result<AiStatus, String> {
    run_command("stop_ai_failed", stop_server).await
}

#[tauri::command]
async fn update_ai_config(ai: AiConfig) -> Result<AiConfig, String> {
    run_command("update_ai_config_failed", move || {
        let mut edit = ConfigEdit::begin()?;
        let ai = if ai.enabled {
            validate_config(&ai)?;
            ai
        } else {
            // Disabling must also work with outdated settings.
            AiConfig {
                enabled: false,
                ..edit.config.ai.clone()
            }
        };
        let restart_required = edit.config.ai != ai;
        edit.config.ai = ai.clone();
        edit.save()?;
        if restart_required {
            cleanup_on_exit();
        }
        Ok(ai)
    })
    .await
}

// The local server has one generation slot. Bind cancellation to the exact
// channel, so a late close from the previous drawer cannot stop a new request.
#[derive(Default)]
struct ActiveAnalysis(Mutex<Option<(u32, Arc<AnalysisControl>)>>);

impl ActiveAnalysis {
    fn register(&self, id: u32) -> Result<Arc<AnalysisControl>, String> {
        let mut active = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if active.is_some() {
            return Err("模型正在分析中，请稍后重试".into());
        }
        let control = Arc::new(AnalysisControl::default());
        *active = Some((id, Arc::clone(&control)));
        Ok(control)
    }

    fn cancel(&self, id: u32) -> bool {
        let active = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, control)) = active.as_ref().filter(|(key, _)| *key == id) {
            control.cancel();
            return true;
        }
        false
    }
}

#[tauri::command]
fn cancel_ai_analysis(request_id: u32, active: tauri::State<'_, ActiveAnalysis>) -> bool {
    active.cancel(request_id)
}

#[tauri::command]
async fn ai_analyze_project(
    project_id: String,
    on_delta: Channel<String>,
    active: tauri::State<'_, ActiveAnalysis>,
) -> Result<AiAnalysis, String> {
    let control = active.register(on_delta.id())?;
    let result = run_command("ai_analysis_failed", move || {
        let config = load_config()?.ai;
        stream_project(&config, &project_id, &control, |delta| {
            on_delta
                .send(delta.to_owned())
                .map_err(|e| format!("无法更新 AI 洞察：{e}"))
        })
    })
    .await;
    active.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    result
}

#[tauri::command]
async fn check_update(
    force: Option<bool>,
    cache: tauri::State<'_, UpdateCache>,
) -> Result<UpdateInfo, String> {
    let cache = cache.inner().clone();
    run_command("check_update_failed", move || {
        check_for_update(force.unwrap_or(false), &cache, env!("CARGO_PKG_VERSION"))
    })
    .await
}

fn directory_overrides(dir: &Path) -> AppDirectoriesOverride {
    AppDirectoriesOverride::Directories(AppDirectoryOverrides {
        config: Some(dir.to_owned()),
        data: Some(dir.to_owned()),
        local_data: Some(dir.join("webview")),
        cache: Some(dir.join("webcache")),
        log: Some(dir.join("logs")),
    })
}

fn main() {
    let mut context = tauri::generate_context!();
    context.config_mut().app.app_directories_override = Some(directory_overrides(&cache_dir()));
    tauri::Builder::default()
        .manage(ActiveAnalysis::default())
        .manage(UpdateCache::default())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|_window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                cleanup_on_exit();
            }
        })
        .setup(|app| {
            ensure_cache_dir().map_err(|e| e.to_string())?;
            if !rules_path().try_exists()? {
                save_rules(&RuleConfig::default())?;
            }
            if let Some(warning) = system_drive_warning() {
                eprintln!("{}", warning);
            }
            window_state::create(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard,
            scan_projects_cmd,
            update_config,
            update_rules,
            reveal_in_explorer,
            get_recent_commits,
            get_project_todos,
            pick_project_folder,
            save_note,
            open_todo,
            get_ai_status,
            start_ai_model,
            stop_ai_model,
            update_ai_config,
            ai_analyze_project,
            cancel_ai_analysis,
            check_update
        ])
        .run(context)
        .expect("Pulseboard 启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_cancel_does_not_target_another_analysis() {
        let active = ActiveAnalysis::default();
        assert!(!active.cancel(1));
        let _current = active.register(u32::MAX).unwrap();
        assert!(active.register(2).is_err());
        assert!(!active.cancel(1));
        assert!(active.cancel(u32::MAX));
    }

    #[test]
    fn settings_validate_intervals_and_preserve_independent_fields() {
        let mut current = AppConfig::default();
        let previous = current.clone();
        current.ai.enabled = true;
        current.notes.insert("id".into(), "new".into());
        let mut config = previous.clone();
        for seconds in [1, 9, 86_401, u64::MAX] {
            config.refresh_interval_sec = seconds;
            assert!(apply_settings(&mut current, config.clone(), Some(&previous)).is_err());
            assert_eq!(current.refresh_interval_sec, previous.refresh_interval_sec);
        }
        for seconds in [0, 10, 86_400] {
            let baseline = current.clone();
            config.refresh_interval_sec = seconds;
            apply_settings(&mut current, config.clone(), Some(&baseline)).unwrap();
            assert_eq!(current.refresh_interval_sec, seconds);
            assert!(current.ai.enabled);
            assert_eq!(current.notes["id"], "new");
        }
    }

    #[test]
    fn rejects_edits_based_on_stale_roots_or_ignore_rules() {
        let baseline = AppConfig::default();
        let mut current = baseline.clone();
        current.roots.push("CLI".into());
        assert!(apply_settings(&mut current, baseline.clone(), Some(&baseline)).is_err());
        assert_eq!(current.roots, ["CLI"]);
        let mut current = baseline.clone();
        current.ignore.names.push("temp".into());
        assert!(apply_settings(&mut current, baseline.clone(), Some(&baseline)).is_err());
        assert_eq!(current.ignore.names, ["temp"]);
    }

    #[test]
    fn all_desktop_directories_follow_the_cache() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let AppDirectoriesOverride::Directories(paths) = directory_overrides(dir) else {
            panic!("expected individual directory overrides");
        };
        assert_eq!(paths.config.as_deref(), Some(dir));
        assert_eq!(paths.data.as_deref(), Some(dir));
        assert_eq!(paths.local_data, Some(dir.join("webview")));
        assert_eq!(paths.cache, Some(dir.join("webcache")));
        assert_eq!(paths.log, Some(dir.join("logs")));
    }
}
