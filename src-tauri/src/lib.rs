pub mod core {
    pub mod discovery;
    pub mod git;
    pub mod model;
    pub mod paths;
    pub mod scanner;
    pub mod static_info;
}

pub use core::model::{AppConfig, ProjectInfo, ScanResult, TodoItem};
pub use core::scanner::{scan_projects, scan_with_config};
