#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(feature = "gui")]

use pulseboard_core::core::ai::{
    ai_status, analyze_project, cleanup_on_exit, ensure_server, stop_server,
};
use pulseboard_core::core::db::Database;
use pulseboard_core::core::git::recent_commits;
use pulseboard_core::core::model::{
    AiAnalysis, AiConfig, AiStatus, AppConfig, CommitItem, DashboardData, DashboardProject,
    RuleConfig, ScanProgress,
};
use pulseboard_core::core::paths::{
    cache_dir, ensure_cache_dir, load_config, normalize_path, save_config, system_drive_warning,
};
use pulseboard_core::core::rules::{assess_all, load_rules, save_rules};
use pulseboard_core::core::scanner::scan_with_progress;
use std::path::{Component, Path};
use tauri::{Emitter, WebviewWindowBuilder, Window};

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
) -> Result<DashboardData, String> {
    let rules = load_rules();
    let mut config = load_config();
    // SQLite is authoritative for notes; config.json is a synced mirror.
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    let projects = match assessed {
        Some(projects) => projects,
        None => {
            let snapshot = db.load_snapshot().map_err(|e| e.to_string())?;
            let raw_projects: Vec<_> = snapshot.into_iter().map(|d| d.project).collect();
            assess_all(&raw_projects, &rules, chrono::Utc::now().timestamp())
        }
    };
    let mut warnings = Vec::new();
    if let Some(w) = system_drive_warning() {
        warnings.push(w);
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
fn get_dashboard() -> Result<DashboardData, String> {
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let last_scan_at = db.last_scan_at().map_err(|e| e.to_string())?;
    build_dashboard(&db, last_scan_at, 0, true, None)
}

#[tauri::command]
async fn scan_projects_cmd(window: Window, full: bool) -> Result<DashboardData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config();
        let rules = load_rules();
        let emit = |p: ScanProgress| {
            let _ = window.emit("scan-progress", p);
        };
        let result = scan_with_progress(&config, !full, emit);
        let now = chrono::Utc::now().timestamp();
        let assessed = assess_all(&result.projects, &rules, now);
        let assessment_pairs: Vec<(String, _)> = assessed
            .iter()
            .map(|d| (d.project.id.clone(), d.assessment.clone()))
            .collect();
        let db = Database::open_default().map_err(|e| e.to_string())?;
        db.save_snapshot(&result.projects, &assessment_pairs)
            .map_err(|e| e.to_string())?;
        emit(ScanProgress {
            phase: "done".into(),
            current: result.projects.len(),
            total: result.projects.len(),
            message: format!(
                "扫描完成：{} 个项目，耗时 {}ms",
                result.projects.len(),
                result.duration_ms
            ),
        });
        build_dashboard(
            &db,
            Some(now),
            result.duration_ms,
            result.incremental,
            Some(assessed),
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
fn get_recent_commits(path: String, limit: Option<usize>) -> Result<Vec<CommitItem>, String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {}", path));
    }
    let limit = limit.unwrap_or(12).clamp(1, 50);
    Ok(recent_commits(target, limit))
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
    notes.insert(project_id.clone(), content.clone());
    config.notes = notes;
    save_config(&config)
        .map_err(|e| format!("保存备注失败：无法写入配置文件（SQLite 未修改）: {}", e))?;
    if let Err(e) = db.save_note(&project_id, &content) {
        // Roll back the config mirror so both stores stay consistent on DB failure.
        let rollback = save_config(&previous_config).map_err(|re| {
            format!("保存备注失败: {}；且回滚配置文件失败: {}", e, re)
        });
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
        && !file.contains("..")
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
    let abs_str = abs.to_string_lossy().into_owned();
    let abs_clean = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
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
fn get_ai_status() -> Result<AiStatus, String> {
    let config = load_config().ai;
    Ok(ai_status(&config))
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
fn stop_ai_model() -> Result<AiStatus, String> {
    stop_server()
}

#[tauri::command]
fn update_ai_config(ai: AiConfig) -> Result<AiConfig, String> {
    // Notes are authoritative in SQLite; never let a stale frontend config wipe them.
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let mut config = load_config();
    let previous_ai = config.ai.clone();
    let managed_before = ai_status(&previous_ai).managed;
    let model_or_port_changed =
        previous_ai.model != ai.model || previous_ai.port != ai.port || previous_ai.llama_exe != ai.llama_exe;
    config.notes = db.load_notes().map_err(|e| e.to_string())?;
    config.ai = ai.clone();
    save_config(&config).map_err(|e| e.to_string())?;
    if model_or_port_changed && managed_before {
        let _ = stop_server();
    }
    Ok(ai)
}

#[tauri::command]
#[allow(non_snake_case)]
async fn ai_analyze_project(projectId: String) -> Result<AiAnalysis, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = load_config().ai;
        analyze_project(&config, &projectId)
    })
    .await
    .map_err(|e| format!("AI 分析任务执行失败: {}", e))?
}

fn main() {
    tauri::Builder::default()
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
            save_note,
            open_todo,
            get_ai_status,
            start_ai_model,
            stop_ai_model,
            update_ai_config,
            ai_analyze_project
        ])
        .run(tauri::generate_context!())
        .expect("Pulseboard 启动失败");
}

#[cfg(test)]
mod tests {
    use super::split_command_line;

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
            vec![
                r"C:\tools\editor.exe".to_string(),
                "--flag=a b".to_string(),
            ]
        );
        assert_eq!(
            split_command_line(r#"  "code.cmd" -g  "#),
            vec!["code.cmd", "-g"]
        );
        assert!(split_command_line("   ").is_empty());
    }
}
