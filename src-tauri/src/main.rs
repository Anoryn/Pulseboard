#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(feature = "gui")]

use pulseboard_core::core::db::Database;
use pulseboard_core::core::git::recent_commits;
use pulseboard_core::core::model::{
    AppConfig, CommitItem, DashboardData, RuleConfig, ScanProgress,
};
use pulseboard_core::core::paths::{
    cache_dir, ensure_cache_dir, load_config, normalize_path, save_config, system_drive_warning,
};
use pulseboard_core::core::rules::{assess_all, load_rules, save_rules};
use pulseboard_core::core::scanner::scan_with_progress;
use std::path::{Component, Path};
use tauri::{Emitter, WebviewWindowBuilder, Window};

fn build_dashboard(
    last_scan_at: Option<i64>,
    scan_duration_ms: u64,
    incremental: bool,
) -> Result<DashboardData, String> {
    let config = load_config();
    let rules = load_rules();
    let db = Database::open_default().map_err(|e| e.to_string())?;
    let snapshot = db.load_snapshot().map_err(|e| e.to_string())?;
    let raw_projects: Vec<_> = snapshot.into_iter().map(|d| d.project).collect();
    let projects = assess_all(&raw_projects, &rules, chrono::Utc::now().timestamp());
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
    build_dashboard(last_scan_at, 0, true)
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
        build_dashboard(Some(now), result.duration_ms, result.incremental)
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
    db.save_note(&project_id, &content)
        .map_err(|e| e.to_string())?;
    let mut config = load_config();
    config.notes.insert(project_id, content);
    save_config(&config).map_err(|e| e.to_string())?;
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
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if let Ok(editor) = std::env::var("PULSEBOARD_EDITOR") {
            let editor = editor.trim();
            if !editor.is_empty() {
                let mut cmd = std::process::Command::new(editor);
                cmd.arg(&locator).creation_flags(CREATE_NO_WINDOW);
                if cmd.spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        for exe in ["code", "code.cmd"] {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("-g").arg(&locator).creation_flags(CREATE_NO_WINDOW);
            if cmd.spawn().is_ok() {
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
            let editor = editor.trim();
            if !editor.is_empty() {
                let mut cmd = std::process::Command::new(editor);
                cmd.arg(&locator);
                if cmd.spawn().is_ok() {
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

fn main() {
    tauri::Builder::default()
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
            open_todo
        ])
        .run(tauri::generate_context!())
        .expect("Pulseboard 启动失败");
}
