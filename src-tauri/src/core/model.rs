use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoItem {
    /// Relative path inside the project (forward slashes).
    pub file: String,
    pub line: usize,
    /// TODO / FIXME / HACK
    pub kind: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitInfo {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub dirty_files: usize,
    pub stash_count: usize,
    /// Unix timestamp (seconds) of the most recent commit.
    pub last_commit_time: Option<i64>,
    pub last_commit_message: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub commits_30d: usize,
    pub head_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitItem {
    /// Short (abbreviated) commit hash.
    pub hash: String,
    /// Full 40-character commit hash.
    pub full_hash: String,
    /// Commit subject line.
    pub message: String,
    /// Author name.
    pub author: String,
    /// Unix timestamp (seconds) of the commit.
    pub time: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StructureInfo {
    /// Languages sorted by source file count descending.
    pub languages: Vec<String>,
    /// Detected frameworks / ecosystems (e.g. React, Tauri, Django).
    pub tech_stack: Vec<String>,
    pub has_readme: bool,
    pub has_tests: bool,
    /// Dependency names parsed from manifest files (read-only).
    pub dependencies: Vec<String>,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// Stable id derived from the canonical absolute path.
    pub id: String,
    pub name: String,
    /// Normalized absolute path.
    pub path: String,
    pub markers: Vec<String>,
    pub git: GitInfo,
    pub todos: Vec<TodoItem>,
    pub todo_count: usize,
    pub structure: StructureInfo,
    /// Unix timestamp (seconds) of the newest file modification.
    pub last_modified: Option<i64>,
    /// Incremental fingerprint; empty when not computed.
    pub fingerprint: String,
    /// True when static data was reused from cache in this run.
    pub cached: bool,
    pub scanned_at: i64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IgnoreConfig {
    /// Exact absolute paths (or directories) to ignore.
    pub paths: Vec<String>,
    /// Directory/file names to ignore anywhere, e.g. "sandbox".
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleConfig {
    /// Days without activity before a clean project is considered stalled.
    pub stale_days: u64,
    /// Days without activity at which pending issues escalate to attention.
    pub attention_stale_days: u64,
    /// TODO count at or above this value triggers attention.
    pub todo_threshold: usize,
    pub check_readme: bool,
    pub check_tests: bool,
}

impl Default for RuleConfig {
    fn default() -> Self {
        Self {
            stale_days: 30,
            attention_stale_days: 14,
            todo_threshold: 10,
            check_readme: true,
            check_tests: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProjectStatus {
    Attention,
    Active,
    Stalled,
}

impl ProjectStatus {
    pub fn label(self) -> &'static str {
        match self {
            ProjectStatus::Attention => "该关注",
            ProjectStatus::Active => "活跃中",
            ProjectStatus::Stalled => "已搁置",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            ProjectStatus::Attention => 0,
            ProjectStatus::Active => 1,
            ProjectStatus::Stalled => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectAssessment {
    pub status: ProjectStatus,
    pub status_label: String,
    /// Higher means more urgent; used for default dashboard ordering.
    pub score: i32,
    /// Short Chinese explanations, ordered by importance.
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardProject {
    pub project: ProjectInfo,
    pub assessment: ProjectAssessment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardData {
    pub projects: Vec<DashboardProject>,
    pub config: AppConfig,
    pub rules: RuleConfig,
    pub cache_dir: String,
    pub warnings: Vec<String>,
    pub last_scan_at: Option<i64>,
    pub scan_duration_ms: u64,
    pub incremental: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub roots: Vec<String>,
    pub ignore: IgnoreConfig,
    pub refresh_interval_sec: u64,
    pub rules: RuleConfig,
    #[serde(default)]
    pub notes: HashMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            ignore: IgnoreConfig::default(),
            refresh_interval_sec: 300,
            rules: RuleConfig::default(),
            notes: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredProject {
    pub path: std::path::PathBuf,
    pub markers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub projects: Vec<ProjectInfo>,
    pub root_count: usize,
    pub incremental: bool,
    pub reused_count: usize,
    pub duration_ms: u64,
    pub cache_dir: String,
    pub warnings: Vec<String>,
}
