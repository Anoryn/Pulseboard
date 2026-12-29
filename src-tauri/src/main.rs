#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(feature = "gui")]

use pulseboard_core::core::ai::{
    ai_status, cleanup_on_exit, ensure_server, stop_server, stream_project, validate_config,
    AnalysisControl,
};
use pulseboard_core::core::db::Database;
use pulseboard_core::core::git::recent_commits;
use pulseboard_core::core::model::{
    AiAnalysis, AiConfig, AiStatus, AppConfig, CommitItem, DashboardData, DashboardProject,
    RuleConfig, ScanProgress,
};
use pulseboard_core::core::paths::{
    cache_dir, ensure_cache_dir, load_config, normalize_path, regular_path, save_config,
    system_drive_warning,
};
use pulseboard_core::core::rules::{assess_owned, load_rules, save_rules};
use pulseboard_core::core::scanner::scan_with_progress;
use pulseboard_core::TodoItem;
use std::path::{Component, Path};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::{Emitter, WebviewWindowBuilder, Window};
use tauri_plugin_dialog::DialogExt;

/// Split a command line into tokens while honoring double quotes, so values like
/// `"C:\Program Files\Editor\Code.exe" -g` are parsed as program + arguments.
fn split_command_line(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
                current.push('"');
            } else {
                in_quotes = !in_quotes;
            }
            in_token = true;
        } else if c.is_whitespace() && !in_quotes {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
            }
        } else {
            current.push(c);
            in_token = true;
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

#[cfg(windows)]
fn quote_cmd_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg.chars().any(|c| {
            c.is_whitespace() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '%' | '(' | ')')
        });
    if needs_quotes {
        format!("\"{}\"", arg.replace('"', "\"\""))
    } else {
        arg.to_string()
    }
}

/// Launch a user-configured editor (or VS Code fallback) with `locator` appended.
/// `.cmd`/`.bat` shims are executed through `cmd /C` because CreateProcess cannot run them.
#[cfg(windows)]
fn spawn_editor(command_line: &str, locator: &str) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut parts = split_command_line(command_line);
    if parts.is_empty() || parts[0].is_empty() {
        return false;
    }
    let program = parts.remove(0);
    let is_batch = Path::new(&program)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));

    let mut cmd = if is_batch {
        // `""<program>" <args...>"` survives cmd.exe /C quote stripping; raw_arg avoids
        // Rust's `\"` escaping, which cmd.exe does not interpret as an escape.
        let mut line = format!("\"\"{}\"", program);
        for arg in &parts {
            line.push(' ');
            line.push_str(&quote_cmd_arg(arg));
        }
        line.push(' ');
        line.push_str(&quote_cmd_arg(locator));
        line.push('"');
        let mut c = std::process::Command::new("cmd.exe");
        c.raw_arg(format!("/C {}", line));
        c
    } else {
        let mut c = std::process::Command::new(&program);
        c.args(&parts).arg(locator);
        c
    };
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().is_ok()
}

/// `assessed` lets a scan command reuse projects already assessed in this
/// invocation instead of reloading the SQLite snapshot and assessing twice.
fn build_dashboard(
    db: &Database,
    last_scan_at: Option<i64>,
    scan_duration_ms: u64,
    incremental: bool,
    assessed: Option<Vec<DashboardProject>>,
    warnings: Vec<String>,
) -> Result<DashboardData, String> {
    let rules = load_rules();
    let mut config = load_config();
    config.rules = rules.clone();
    // SQLite is authoritative for notes; config.json is a synced mirror.
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    let mut projects = match assessed {
        Some(projects) => projects,
        None => {
            let snapshot = db.load_snapshot().map_err(|e| e.to_string())?;
            assess_owned(
                snapshot.into_iter().map(|d| d.project),
                &rules,
                chrono::Utc::now().timestamp(),
            )
        }
    };
    // The drawer shows up to 30 lines. Keep all entries in SQLite and CLI results,
    // and send only the preview plus the full count over the webview bridge.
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
    tauri::async_runtime::spawn_blocking(|| {
        let db = Database::open_default().map_err(|e| e.to_string())?;
        let last_scan_at = db.last_scan_at().map_err(|e| e.to_string())?;
        build_dashboard(
            &db,
            last_scan_at,
            0,
            true,
            None,
            system_drive_warning().into_iter().collect(),
        )
    })
    .await
    .map_err(|e| format!("读取项目快照失败: {e}"))?
}

#[tauri::command]
async fn scan_projects_cmd(window: Window, full: bool) -> Result<DashboardData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config();
        let emit = |p: ScanProgress| {
            let _ = window.emit("scan-progress", p);
        };
        let result = scan_with_progress(&config, !full, emit);
        let now = chrono::Utc::now().timestamp();
        let assessed = assess_owned(result.projects, &load_rules(), now);
        let db = Database::open_default().map_err(|e| e.to_string())?;
        db.save_dashboard(&assessed).map_err(|e| e.to_string())?;
        emit(ScanProgress {
            phase: "done".into(),
            current: assessed.len(),
            total: assessed.len(),
            message: format!(
                "扫描完成：{} 个项目，耗时 {}ms",
                assessed.len(),
                result.duration_ms
            ),
        });
        build_dashboard(
            &db,
            Some(now),
            result.duration_ms,
            result.incremental,
            Some(assessed),
            result.warnings,
        )
    })
    .await
    .map_err(|e| format!("扫描任务执行失败: {}", e))?
}

#[tauri::command]
fn update_config(config: AppConfig) -> Result<AppConfig, String> {
    // Notes are authoritative in SQLite; never let a stale frontend config wipe them.
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let mut config = config;
    // Folder and interval edits must not undo a newer AI or rule change.
    config.ai = load_config().ai;
    config.rules = load_rules();
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    save_config(&config).map_err(|e| e.to_string())?;
    Ok(config)
}

#[tauri::command]
fn update_rules(rules: RuleConfig) -> Result<RuleConfig, String> {
    save_rules(&rules).map_err(|e| e.to_string())?;
    let saved = load_rules();
    let mut config = load_config();
    config.rules = saved.clone();
    save_config(&config).map_err(|e| e.to_string())?;
    Ok(saved)
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    let target = std::path::Path::new(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {}", path));
    }
    #[cfg(windows)]
    {
        let arg = if target.is_dir() {
            path.clone()
        } else {
            format!("/select,\"{}\"", path)
        };
        std::process::Command::new("explorer")
            .arg(arg)
            .spawn()
            .map_err(|e| format!("无法打开资源管理器: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
async fn pick_project_folder(window: Window) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_title("选择项目根目录")
            .blocking_pick_folder()
            .map(|folder| folder.to_string())
    })
    .await
    .map_err(|e| format!("选择目录失败: {e}"))
}

#[tauri::command]
async fn get_project_todos(
    project_id: String,
    fingerprint: String,
) -> Result<Vec<TodoItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_default().map_err(|e| e.to_string())?;
        db.load_todos(&project_id, &fingerprint)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "项目快照已变化或不完整，请刷新后重试".to_string())
    })
    .await
    .map_err(|e| format!("读取待办失败：{e}"))?
}

#[tauri::command]
async fn get_recent_commits(path: String, limit: Option<usize>) -> Result<Vec<CommitItem>, String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {}", path));
    }
    let limit = limit.unwrap_or(12).clamp(1, 50);
    tauri::async_runtime::spawn_blocking(move || recent_commits(Path::new(&path), limit))
        .await
        .map_err(|e| format!("读取最近提交失败: {e}"))
}

#[tauri::command]
fn save_note(project_id: String, content: String) -> Result<(), String> {
    if content.chars().count() > 20_000 {
        return Err("备注内容不能超过 20000 个字符".to_string());
    }
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let previous_config = load_config();
    let mut config = previous_config.clone();
    // Start from authoritative SQLite notes so config.json mirrors the database.
    let mut notes = db.load_notes().map_err(|e| e.to_string())?;
    if content.is_empty() {
        notes.remove(&project_id);
    } else {
        notes.insert(project_id.clone(), content.clone());
    }
    config.notes = notes;
    save_config(&config)
        .map_err(|e| format!("保存备注失败：无法写入配置文件（SQLite 未修改）: {}", e))?;
    if let Err(e) = db.save_note(&project_id, &content) {
        // Roll back the config mirror so both stores stay consistent on DB failure.
        let rollback = save_config(&previous_config)
            .map_err(|re| format!("保存备注失败: {}；且回滚配置文件失败: {}", e, re));
        return Err(match rollback {
            Err(msg) => msg,
            Ok(()) => format!("保存备注失败（已回滚配置文件）: {}", e),
        });
    }
    Ok(())
}

#[tauri::command]
fn open_todo(project_path: String, file: String, line: usize) -> Result<(), String> {
    let root = Path::new(&project_path);
    if !root.is_dir() {
        return Err(format!("项目目录不存在: {}", project_path));
    }
    let rel = Path::new(&file);
    let safe_rel = !file.trim().is_empty()
        && !file.contains(':')
        && !rel.is_absolute()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !safe_rel {
        return Err(format!("非法的相对文件路径: {}", file));
    }

    let root_canon = std::fs::canonicalize(root).map_err(|e| format!("无法解析项目目录: {}", e))?;
    let abs = std::fs::canonicalize(root_canon.join(rel))
        .map_err(|e| format!("目标文件不存在或无法访问: {}", e))?;
    if !abs.starts_with(&root_canon) || !abs.is_file() {
        return Err(format!("目标文件不在项目目录内或不是文件: {}", file));
    }
    let abs_clean = regular_path(&abs.to_string_lossy());
    let locator = format!("{}:{}", abs_clean, line);

    #[cfg(windows)]
    {
        if let Ok(editor) = std::env::var("PULSEBOARD_EDITOR") {
            if spawn_editor(editor.trim(), &locator) {
                return Ok(());
            }
        }
        for candidate in ["code -g", "code.cmd -g"] {
            if spawn_editor(candidate, &locator) {
                return Ok(());
            }
        }
        std::process::Command::new("explorer")
            .arg(format!("/select,\"{}\"", abs_clean))
            .spawn()
            .map_err(|e| format!("无法打开文件位置: {}", e))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if let Ok(editor) = std::env::var("PULSEBOARD_EDITOR") {
            let mut parts = split_command_line(editor.trim());
            if !parts.is_empty() && !parts[0].is_empty() {
                let program = parts.remove(0);
                if std::process::Command::new(program)
                    .args(&parts)
                    .arg(&locator)
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
        let parent = abs.parent().unwrap_or(&root_canon);
        std::process::Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map_err(|e| format!("无法打开文件位置: {}", e))?;
        Ok(())
    }
}

#[tauri::command]
async fn get_ai_status() -> Result<AiStatus, String> {
    tauri::async_runtime::spawn_blocking(|| ai_status(&load_config().ai))
        .await
        .map_err(|e| format!("检测本地 AI 失败: {e}"))
}

#[tauri::command]
async fn start_ai_model() -> Result<AiStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config().ai;
        ensure_server(&config)
    })
    .await
    .map_err(|e| format!("启动本地模型任务执行失败: {}", e))?
}

#[tauri::command]
async fn stop_ai_model() -> Result<AiStatus, String> {
    tauri::async_runtime::spawn_blocking(stop_server)
        .await
        .map_err(|e| format!("停止本地模型失败: {e}"))?
}

#[tauri::command]
fn update_ai_config(ai: AiConfig) -> Result<AiConfig, String> {
    let mut config = load_config();
    let ai = if ai.enabled {
        validate_config(&ai)?;
        ai
    } else {
        // Disabling must also work with outdated settings. Keep the saved
        // parameters and validate them when inference is enabled again.
        AiConfig {
            enabled: false,
            ..config.ai.clone()
        }
    };
    // Notes are authoritative in SQLite; never let a stale frontend config wipe them.
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let restart_required = config.ai != ai;
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    config.ai = ai.clone();
    save_config(&config).map_err(|e| e.to_string())?;
    if restart_required {
        cleanup_on_exit();
    }
    Ok(ai)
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
    let result = tauri::async_runtime::spawn_blocking(move || {
        let config = load_config().ai;
        stream_project(&config, &project_id, &control, |delta| {
            on_delta
                .send(delta.to_owned())
                .map_err(|e| format!("无法更新 AI 洞察：{e}"))
        })
    })
    .await;
    active.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    result.map_err(|e| format!("AI 分析任务执行失败: {e}"))?
}

fn main() {
    tauri::Builder::default()
        .manage(ActiveAnalysis::default())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|_window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                cleanup_on_exit();
            }
        })
        .setup(|app| {
            ensure_cache_dir().map_err(|e| e.to_string())?;
            if !pulseboard_core::core::paths::rules_path().exists() {
                save_rules(&load_rules()).map_err(|e| e.to_string())?;
            }
            if let Some(warning) = system_drive_warning() {
                eprintln!("{}", warning);
            }
            let webview_data = cache_dir().join("webview");
            let config = app.config().app.windows[0].clone();
            WebviewWindowBuilder::from_config(app.handle(), &config)?
                .data_directory(webview_data)
                .build()?;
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
            cancel_ai_analysis
        ])
        .run(tauri::generate_context!())
        .expect("Pulseboard 启动失败");
}

#[cfg(test)]
mod tests {
    use super::{split_command_line, ActiveAnalysis};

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
    fn split_command_line_handles_quotes_and_args() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\VS Code\Code.exe" -g --wait"#),
            vec![
                r"C:\Program Files\VS Code\Code.exe".to_string(),
                "-g".to_string(),
                "--wait".to_string(),
            ]
        );
        assert_eq!(
            split_command_line(r#"C:\tools\editor.exe --flag="a b""#),
            vec![r"C:\tools\editor.exe".to_string(), "--flag=a b".to_string(),]
        );
        assert_eq!(
            split_command_line(r#"  "code.cmd" -g  "#),
            vec!["code.cmd", "-g"]
        );
        assert!(split_command_line("   ").is_empty());
    }
}
