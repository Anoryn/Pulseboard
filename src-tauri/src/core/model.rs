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

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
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

impl ProjectInfo {
    /// A drive or share root has no file name. The scanner uses the entire
    /// path as its name in this case, which should stay out of titles and AI input.
    pub fn display_name(&self) -> &str {
        if self.name == self.path {
            "根目录项目"
        } else {
            &self.name
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct IgnoreConfig {
    /// Exact absolute paths (or directories) to ignore.
    pub paths: Vec<String>,
    /// Directory/file names to ignore anywhere, e.g. "sandbox".
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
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

/// On-demand local llama.cpp settings. Disabled by default so normal
/// startup incurs zero AI overhead.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    /// None = auto-discover `llama-server.exe` or the unified `llama.exe`.
    pub llama_exe: Option<String>,
    pub models_dir: String,
    /// Absolute path or path relative to `models_dir`.
    pub model: Option<String>,
    pub port: u16,
    pub context_size: u32,
    pub n_gpu_layers: i32,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            llama_exe: None,
            models_dir: r"E:\AIModels".to_string(),
            model: None,
            port: 9940,
            context_size: 4096,
            n_gpu_layers: 99,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiModelInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub is_mmproj: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiStatus {
    pub llama_exe: Option<String>,
    pub models_dir: String,
    pub models: Vec<AiModelInfo>,
    pub selected_model: Option<String>,
    pub port: u16,
    /// Port listening or managed child alive.
    pub running: bool,
    /// True if Pulseboard spawned the server.
    pub managed: bool,
    /// `/health` responded OK.
    pub ready: bool,
}

impl Default for AiStatus {
    fn default() -> Self {
        let ai = AiConfig::default();
        Self {
            llama_exe: None,
            models_dir: ai.models_dir,
            models: Vec::new(),
            selected_model: None,
            port: ai.port,
            running: false,
            managed: false,
            ready: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiAnalysis {
    pub project_id: String,
    pub model: String,
    pub summary: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub roots: Vec<String>,
    pub ignore: IgnoreConfig,
    pub refresh_interval_sec: u64,
    pub rules: RuleConfig,
    #[serde(default)]
    pub notes: HashMap<String, String>,
    #[serde(default)]
    pub ai: AiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            ignore: IgnoreConfig::default(),
            refresh_interval_sec: 300,
            rules: RuleConfig::default(),
            notes: HashMap::new(),
            ai: AiConfig::default(),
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub checked_at: i64,
}
