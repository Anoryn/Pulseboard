#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg(feature = "gui")]

use pulseboard_core::core::db::Database;
use pulseboard_core::core::model::{AppConfig, DashboardData, RuleConfig, ScanProgress};
use pulseboard_core::core::paths::{
    cache_dir, ensure_cache_dir, load_config, normalize_path, save_config, system_drive_warning,
};
use pulseboard_core::core::rules::{assess_all, load_rules, save_rules};
use pulseboard_core::core::scanner::scan_with_progress;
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
            reveal_in_explorer
        ])
        .run(tauri::generate_context!())
        .expect("Pulseboard 启动失败");
}
