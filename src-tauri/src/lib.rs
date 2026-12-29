pub mod core {
    pub mod ai;
    #[cfg(feature = "gui")]
    pub mod db;
    pub mod discovery;
    pub mod git;
    pub mod model;
    pub mod paths;
    pub mod rules;
    pub mod scanner;
    pub mod static_info;
    pub mod update;
}

pub use core::model::{AppConfig, ProjectInfo, ScanResult, TodoItem};
pub use core::rules::{assess_all, load_rules, save_rules};
pub use core::scanner::{scan_projects, scan_with_config, scan_with_progress};
