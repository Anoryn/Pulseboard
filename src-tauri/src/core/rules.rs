use crate::core::model::{
    DashboardProject, ProjectAssessment, ProjectInfo, ProjectStatus, RuleConfig,
};
use crate::core::paths::{ensure_cache_dir, rules_path, write_atomic};
use serde::{Deserialize, Serialize};

/// Clamp user-editable thresholds to sane ranges and keep
/// `stale_days >= attention_stale_days`.
fn normalize(rules: &RuleConfig) -> RuleConfig {
    let stale_days = rules.stale_days.clamp(1, 3650);
    let attention_stale_days = rules.attention_stale_days.clamp(1, stale_days);
    let todo_threshold = rules.todo_threshold.clamp(1, 10_000);
    RuleConfig {
        stale_days,
        attention_stale_days,
        todo_threshold,
        check_readme: rules.check_readme,
        check_tests: rules.check_tests,
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct RulesFileIn {
    stale_days: u64,
    attention_stale_days: u64,
    todo_threshold: usize,
    check_readme: bool,
    check_tests: bool,
}

impl Default for RulesFileIn {
    fn default() -> Self {
        let d = RuleConfig::default();
        Self {
            stale_days: d.stale_days,
            attention_stale_days: d.attention_stale_days,
            todo_threshold: d.todo_threshold,
            check_readme: d.check_readme,
            check_tests: d.check_tests,
        }
    }
}

impl From<RulesFileIn> for RuleConfig {
    fn from(raw: RulesFileIn) -> Self {
        normalize(&Self {
            stale_days: raw.stale_days,
            attention_stale_days: raw.attention_stale_days,
            todo_threshold: raw.todo_threshold,
            check_readme: raw.check_readme,
            check_tests: raw.check_tests,
        })
    }
}

#[derive(Serialize)]
struct RulesHelp {
    stale_days: &'static str,
    attention_stale_days: &'static str,
    todo_threshold: &'static str,
    check_readme: &'static str,
    check_tests: &'static str,
}

fn rules_help() -> RulesHelp {
    RulesHelp {
        stale_days: "无未决项且超过该天数无活动 -> 已搁置",
        attention_stale_days: "有未决事项且超过该天数未动 -> 该关注",
        todo_threshold: "TODO/FIXME/HACK 数量达到该值 -> 该关注",
        check_readme: "是否将缺少 README 视为需要关注",
        check_tests: "是否将缺少测试视为需要关注",
    }
}

#[derive(Serialize)]
struct RulesFileOut<'a> {
    #[serde(rename = "_说明")]
    help: RulesHelp,
    #[serde(flatten)]
    rules: &'a RuleConfig,
}

/// Load thresholds from `cache/rules.json`, falling back to defaults on
/// missing/invalid files. Unknown fields (including `_说明`) are ignored, and
/// legacy configs without `attention_stale_days` get the default of 14 days.
pub fn load_rules() -> RuleConfig {
    load_rules_from(&rules_path())
}

/// Load thresholds from an explicit path (used by portable config and tests).
pub fn load_rules_from(path: &std::path::Path) -> RuleConfig {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<RulesFileIn>(&text)
            .map(RuleConfig::from)
            .unwrap_or_default(),
        Err(_) => RuleConfig::default(),
    }
}

/// Write normalized thresholds as pretty JSON with Chinese `_说明` metadata.
pub fn save_rules(rules: &RuleConfig) -> std::io::Result<()> {
    ensure_cache_dir()?;
    save_rules_to(&rules_path(), rules)
}

/// Write normalized thresholds to an explicit path.
pub fn save_rules_to(path: &std::path::Path, rules: &RuleConfig) -> std::io::Result<()> {
    let normalized = normalize(rules);
    let out = RulesFileOut {
        help: rules_help(),
        rules: &normalized,
    };
    let text = serde_json::to_string_pretty(&out)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(path, text.as_bytes())
}

fn days_idle_of(project: &ProjectInfo, now: i64) -> i64 {
    let last_activity = match (project.last_modified, project.git.last_commit_time) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    match last_activity {
        Some(ts) => (now.saturating_sub(ts) / 86400).max(0),
        None => i64::MAX,
    }
}

fn scaled(value: usize, factor: i64) -> i64 {
    (value.min(i64::MAX as usize) as i64).saturating_mul(factor)
}

fn compute_score(
    project: &ProjectInfo,
    rules: &RuleConfig,
    status: ProjectStatus,
    days_idle: i64,
) -> i32 {
    let mut score: i64 = match status {
        ProjectStatus::Attention => 1000,
        ProjectStatus::Active => 300,
        ProjectStatus::Stalled => 0,
    };
    score = score.saturating_add(scaled(project.git.dirty_files, 8));
    score = score.saturating_add(scaled(project.todo_count, 4));
    if rules.check_readme && !project.structure.has_readme {
        score = score.saturating_add(15);
    }
    if rules.check_tests && !project.structure.has_tests {
        score = score.saturating_add(15);
    }
    score = score.saturating_add(scaled(project.git.stash_count, 5));
    score = score.saturating_add(scaled(project.git.ahead, 3));

    // Activity bonus only applies to Attention / Active, never to Stalled.
    if status != ProjectStatus::Stalled {
        let idle_i32 = days_idle.min(i32::MAX as i64) as i32;
        let recency = 60i32.saturating_sub(idle_i32).max(0) as i64;
        score = score.saturating_add(scaled(project.git.commits_30d, 2));
        score = score.saturating_add(recency);
    }
    score.min(i32::MAX as i64) as i32
}

fn build_reasons(
    project: &ProjectInfo,
    rules: &RuleConfig,
    status: ProjectStatus,
    days_idle: i64,
) -> Vec<String> {
    let mut reasons = Vec::new();
    let git = &project.git;
    let structure = &project.structure;

    if git.dirty_files > 0 {
        if days_idle <= 3 {
            reasons.push(format!("{} 个未提交文件，近 3 天有活动", git.dirty_files));
        } else if days_idle == i64::MAX {
            reasons.push(format!("有 {} 个未提交文件", git.dirty_files));
        } else {
            reasons.push(format!(
                "{} 个未提交文件，已 {} 天无活动",
                git.dirty_files, days_idle
            ));
        }
    }

    if project.todo_count >= rules.todo_threshold {
        reasons.push(format!(
            "{} 条 TODO 等标记，达到阈值 {}",
            project.todo_count, rules.todo_threshold
        ));
    }

    let missing_readme = rules.check_readme && !structure.has_readme;
    let missing_tests = rules.check_tests && !structure.has_tests;
    match (missing_readme, missing_tests) {
        (true, true) => reasons.push("缺少 README 和测试".to_string()),
        (true, false) => reasons.push("缺少 README".to_string()),
        (false, true) => reasons.push("缺少测试".to_string()),
        (false, false) => {}
    }

    let idle_days = days_idle.max(0) as u64;
    if days_idle == i64::MAX {
        reasons.push("暂无文件改动或提交记录".into());
    } else if status == ProjectStatus::Stalled {
        reasons.push(format!("已 {} 天无活动，暂无未决事项", days_idle));
    } else if status == ProjectStatus::Attention && idle_days >= rules.attention_stale_days {
        reasons.push(format!("已 {} 天无活动，仍有未决事项", days_idle));
    }

    if git.commits_30d > 0 {
        reasons.push(format!("近 30 天有 {} 次提交", git.commits_30d));
    } else if days_idle <= 3 && git.dirty_files == 0 {
        reasons.push("近 3 天有活动".into());
    }

    if project.todo_count > 0 && project.todo_count < rules.todo_threshold {
        reasons.push(format!(
            "{} 条 TODO 等标记，低于阈值 {}",
            project.todo_count, rules.todo_threshold
        ));
    }
    if git.stash_count > 0 {
        reasons.push(format!("有 {} 个 stash 未清理", git.stash_count));
    }

    let mut sync = Vec::new();
    if git.ahead > 0 {
        sync.push(format!("领先远端 {} 个提交", git.ahead));
    }
    if git.behind > 0 {
        sync.push(format!("落后远端 {} 个提交", git.behind));
    }
    if !sync.is_empty() {
        reasons.push(sync.join("，"));
    }

    reasons.truncate(3);
    reasons
}

/// Assess a single project with normalized thresholds.
pub fn assess(project: &ProjectInfo, rules: &RuleConfig, now: i64) -> ProjectAssessment {
    let rules = normalize(rules);
    let days_idle = days_idle_of(project, now);
    let git = &project.git;

    let has_pending = git.dirty_files > 0
        || project.todo_count >= rules.todo_threshold
        || (rules.check_readme && !project.structure.has_readme)
        || (rules.check_tests && !project.structure.has_tests);

    let idle_days = days_idle.max(0) as u64;
    let stale_with_pending =
        idle_days >= rules.attention_stale_days && (project.todo_count > 0 || git.stash_count > 0);

    let status = if has_pending || stale_with_pending {
        ProjectStatus::Attention
    } else if idle_days >= rules.stale_days {
        ProjectStatus::Stalled
    } else {
        ProjectStatus::Active
    };

    ProjectAssessment {
        status,
        status_label: status.label().to_string(),
        score: compute_score(project, &rules, status, days_idle),
        reasons: build_reasons(project, &rules, status, days_idle),
    }
}

/// Assess all projects and sort by `(status.rank(), Reverse(score), name)`.
pub fn assess_all(projects: &[ProjectInfo], rules: &RuleConfig, now: i64) -> Vec<DashboardProject> {
    assess_owned(projects.iter().cloned(), rules, now)
}

/// The GUI owns its scan result, including potentially hundreds of TODOs per project.
pub fn assess_owned(
    projects: impl IntoIterator<Item = ProjectInfo>,
    rules: &RuleConfig,
    now: i64,
) -> Vec<DashboardProject> {
    let mut result: Vec<DashboardProject> = projects
        .into_iter()
        .map(|project| DashboardProject {
            assessment: assess(&project, rules, now),
            project,
        })
        .collect();
    result.sort_by(|a, b| {
        a.assessment
            .status
            .rank()
            .cmp(&b.assessment.status.rank())
            .then(b.assessment.score.cmp(&a.assessment.score))
            .then(a.project.name.cmp(&b.project.name))
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{GitInfo, StructureInfo};
    use crate::core::paths::ensure_cache_dir;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::{Builder, TempDir};

    /// Create an isolated `rules.json` path under `E:\Anoryn\Pulseboard\cache`
    /// without mutating process-wide environment variables.
    struct TempRulesFile {
        _dir: TempDir,
        path: PathBuf,
    }

    impl TempRulesFile {
        fn new() -> Self {
            let base = ensure_cache_dir().expect("cache dir");
            let dir = Builder::new()
                .prefix("pb-rules-")
                .tempdir_in(base)
                .expect("temp rules dir");
            let path = dir.path().join("rules.json");
            Self { _dir: dir, path }
        }
    }

    const NOW: i64 = 1_800_000_000;

    fn make_project(name: &str, days_ago: Option<i64>) -> ProjectInfo {
        ProjectInfo {
            id: name.to_string(),
            name: name.to_string(),
            path: format!("E:/Anoryn/Pulseboard/{}", name),
            markers: vec![],
            git: GitInfo::default(),
            todos: vec![],
            todo_count: 0,
            structure: StructureInfo {
                has_readme: true,
                has_tests: true,
                ..Default::default()
            },
            last_modified: days_ago.map(|d| NOW - d * 86400),
            fingerprint: String::new(),
            cached: false,
            scanned_at: NOW,
            error: None,
        }
    }

    #[test]
    fn reasons_explain_missing_activity_and_only_flag_real_pending_work() {
        let rules = RuleConfig::default();
        let no_time = assess(&make_project("empty", None), &rules, NOW);
        assert_eq!(no_time.reasons, ["暂无文件改动或提交记录"]);
        let mut recent = make_project("clean", Some(16));
        let clean = assess(&recent, &rules, NOW);
        assert_eq!(clean.status, ProjectStatus::Active);
        assert!(!clean.reasons.iter().any(|r| r.contains("未决")));
        recent.todo_count = 1;
        recent.structure.has_tests = false;
        let missing = assess(&recent, &rules, NOW);
        assert!(missing.reasons[0].contains("测试"));
    }

    #[test]
    fn dirty_files_trigger_attention_with_count_reason() {
        let mut p = make_project("dirty", Some(0));
        p.git.dirty_files = 5;
        let a = assess(&p, &RuleConfig::default(), NOW);
        assert_eq!(a.status, ProjectStatus::Attention);
        assert_eq!(a.status_label, "该关注");
        assert!(a.reasons[0].contains("5 个未提交文件"), "{:?}", a.reasons);
        assert!(a.reasons[0].contains("近 3 天有活动"), "{:?}", a.reasons);
    }

    #[test]
    fn todo_threshold_triggers_attention() {
        let rules = RuleConfig::default();
        let mut p = make_project("todos", Some(20));
        p.todo_count = rules.todo_threshold;
        let a = assess(&p, &rules, NOW);
        assert_eq!(a.status, ProjectStatus::Attention);
        assert!(a
            .reasons
            .iter()
            .any(|r| r.contains("TODO") && r.contains("10")));

        p.todo_count = rules.todo_threshold - 1;
        p.last_modified = Some(NOW);
        assert_eq!(assess(&p, &rules, NOW).status, ProjectStatus::Active);
    }

    #[test]
    fn readme_and_tests_follow_switches() {
        let mut p = make_project("docs", Some(0));
        p.structure.has_readme = false;
        p.structure.has_tests = false;
        let default_rules = RuleConfig::default();
        let a = assess(&p, &default_rules, NOW);
        assert_eq!(a.status, ProjectStatus::Attention);
        assert!(a
            .reasons
            .iter()
            .any(|r| r.contains("README") && r.contains("测试")));

        let relaxed = RuleConfig {
            check_readme: false,
            check_tests: false,
            ..Default::default()
        };
        let a = assess(&p, &relaxed, NOW);
        assert_eq!(a.status, ProjectStatus::Active);
        assert!(!a
            .reasons
            .iter()
            .any(|r| r.contains("README") || r.contains("测试")));
    }

    #[test]
    fn clean_and_long_idle_becomes_stalled() {
        let p = make_project("sleepy", Some(60));
        let a = assess(&p, &RuleConfig::default(), NOW);
        assert_eq!(a.status, ProjectStatus::Stalled);
        assert_eq!(a.status_label, "已搁置");
        assert!(a.reasons.iter().any(|r| r.contains("60 天无活动")));
        assert_eq!(a.score, 0);

        // No activity timestamps at all -> treated as very old -> stalled.
        let mut never = make_project("never", None);
        never.git.last_commit_time = None;
        let a = assess(&never, &RuleConfig::default(), NOW);
        assert_eq!(a.status, ProjectStatus::Stalled);
    }

    #[test]
    fn clean_and_recent_becomes_active() {
        let mut p = make_project("fresh", Some(1));
        p.git.commits_30d = 3;
        p.git.ahead = 2;
        let a = assess(&p, &RuleConfig::default(), NOW);
        assert_eq!(a.status, ProjectStatus::Active);
        assert_eq!(a.status_label, "活跃中");
        assert!(a.reasons.iter().any(|r| r.contains("3 次提交")));
        assert!(a.score > 300);
    }

    fn same_rules(a: &RuleConfig, b: &RuleConfig) -> bool {
        a.stale_days == b.stale_days
            && a.attention_stale_days == b.attention_stale_days
            && a.todo_threshold == b.todo_threshold
            && a.check_readme == b.check_readme
            && a.check_tests == b.check_tests
    }

    #[test]
    fn rules_json_roundtrip_help_and_invalid_fallback() {
        let file = TempRulesFile::new();
        let path = &file.path;
        let rules = RuleConfig {
            stale_days: 45,
            attention_stale_days: 20,
            todo_threshold: 7,
            check_readme: false,
            check_tests: true,
        };
        save_rules_to(path, &rules).expect("save rules");
        let text = fs::read_to_string(path).expect("read rules.json");
        let json: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert!(json.get("_说明").is_some(), "missing _说明: {}", text);
        assert_eq!(
            json["_说明"]["stale_days"],
            "无未决项且超过该天数无活动 -> 已搁置"
        );
        assert_eq!(json["stale_days"], 45);
        assert!(
            same_rules(&load_rules_from(path), &rules),
            "roundtrip mismatch"
        );

        // Legacy config without attention_stale_days -> default 14.
        fs::write(path, r#"{"stale_days": 30, "todo_threshold": 10}"#).unwrap();
        assert_eq!(load_rules_from(path).attention_stale_days, 14);

        // Invalid JSON -> default, and clamping on read / write.
        fs::write(path, "{not json").unwrap();
        assert!(same_rules(&load_rules_from(path), &RuleConfig::default()));
        let extreme = RuleConfig {
            stale_days: 99999,
            attention_stale_days: 99999,
            todo_threshold: 0,
            check_readme: true,
            check_tests: true,
        };
        save_rules_to(path, &extreme).unwrap();
        assert!(same_rules(
            &load_rules_from(path),
            &RuleConfig {
                stale_days: 3650,
                attention_stale_days: 3650,
                todo_threshold: 1,
                check_readme: true,
                check_tests: true,
            }
        ));
    }

    #[test]
    fn stale_with_pending_escalates_to_attention() {
        let rules = RuleConfig::default();
        let mut p = make_project("stash", Some(20));
        p.git.stash_count = 2;
        let a = assess(&p, &rules, NOW);
        assert_eq!(a.status, ProjectStatus::Attention);
        assert!(a.reasons.iter().any(|r| r.contains("stash")));

        p.last_modified = Some(NOW - 5 * 86400);
        assert_eq!(assess(&p, &rules, NOW).status, ProjectStatus::Active);
    }

    #[test]
    fn assess_all_orders_attention_first() {
        let mut stalled = make_project("stalled", Some(90));
        stalled.git.commits_30d = 0;
        let mut active = make_project("active", Some(2));
        active.git.commits_30d = 2;
        let mut attention_low = make_project("attention-low", Some(0));
        attention_low.todo_count = 1;
        let mut attention_high = make_project("attention-high", Some(0));
        attention_high.git.dirty_files = 8;
        let mut attention_high_b = make_project("attention-high-b", Some(0));
        attention_high_b.git.dirty_files = 8;

        let projects = vec![
            stalled,
            active,
            attention_low,
            attention_high_b,
            attention_high,
        ];
        let ranked = assess_all(&projects, &RuleConfig::default(), NOW);
        let names: Vec<&str> = ranked.iter().map(|d| d.project.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "attention-high",
                "attention-high-b",
                "attention-low",
                "active",
                "stalled"
            ]
        );
        assert!(ranked[0].assessment.score >= ranked[1].assessment.score);
    }
}
