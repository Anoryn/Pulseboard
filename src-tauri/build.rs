fn main() {
    #[cfg(feature = "gui")]
    {
        let manifest = tauri_build::AppManifest::new().commands(&[
            "get_dashboard",
            "scan_projects_cmd",
            "update_config",
            "update_rules",
            "reveal_in_explorer",
            "get_recent_commits",
            "get_project_todos",
            "pick_project_folder",
            "save_note",
            "open_todo",
            "get_ai_status",
            "start_ai_model",
            "stop_ai_model",
            "update_ai_config",
            "ai_analyze_project",
            "cancel_ai_analysis",
            "check_update",
        ]);
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
            .expect("构建桌面命令权限失败");
    }
}
