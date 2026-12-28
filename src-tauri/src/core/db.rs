#![cfg(feature = "gui")]

use super::model::{DashboardProject, ProjectAssessment, ProjectInfo, ProjectStatus, TodoItem};
use super::paths::{db_path, ensure_cache_dir};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("SQLite 错误: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
}

/// SQLite-backed persistence for dashboard snapshots and per-project notes.
pub struct Database {
    conn: Connection,
}

const SCHEMA_VERSION: i32 = 1;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    status TEXT NOT NULL,
    score INTEGER NOT NULL,
    data_json TEXT NOT NULL,
    assessment_json TEXT NOT NULL,
    scanned_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS notes (
    project_id TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn encode_json<T: Serialize + ?Sized>(value: &T) -> Result<String, DbError> {
    serde_json::to_string(value)
        .map_err(|e| DbError::Sql(rusqlite::Error::ToSqlConversionFailure(Box::new(e))))
}

fn decode_json<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

fn status_str(status: ProjectStatus) -> &'static str {
    match status {
        ProjectStatus::Attention => "attention",
        ProjectStatus::Active => "active",
        ProjectStatus::Stalled => "stalled",
    }
}

fn default_assessment() -> ProjectAssessment {
    ProjectAssessment {
        status: ProjectStatus::Active,
        status_label: ProjectStatus::Active.label().to_string(),
        score: 0,
        reasons: Vec::new(),
    }
}

fn migrate(conn: &Connection) -> Result<(), DbError> {
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version < 1 {
        conn.execute_batch(SCHEMA_V1)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    // Future schema versions can be applied here as incremental steps.
    Ok(())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, DbError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
        )?;
        migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_default() -> Result<Self, DbError> {
        ensure_cache_dir()?;
        Self::open(&db_path())
    }

    /// Atomically replaces all projects, updates `meta.last_scan_at`, and leaves `notes` intact.
    pub fn save_snapshot(
        &self,
        projects: &[ProjectInfo],
        assessments: &[(String, ProjectAssessment)],
    ) -> Result<(), DbError> {
        let by_id: HashMap<&str, &ProjectAssessment> = assessments
            .iter()
            .map(|(id, assessment)| (id.as_str(), assessment))
            .collect();
        let fallback = default_assessment();
        self.save_rows(projects.iter().map(|project| {
            let assessment = by_id.get(project.id.as_str()).copied().unwrap_or(&fallback);
            (project, assessment)
        }))
    }

    pub fn save_dashboard(&self, projects: &[DashboardProject]) -> Result<(), DbError> {
        self.save_rows(
            projects
                .iter()
                .map(|item| (&item.project, &item.assessment)),
        )
    }

    fn save_rows<'a>(
        &self,
        rows: impl Iterator<Item = (&'a ProjectInfo, &'a ProjectAssessment)>,
    ) -> Result<(), DbError> {
        let mut scanned_at = None;
        // `&self` API: caller owns the Database and does not share the connection across threads.
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM projects", [])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO projects
                    (id, name, path, status, score, data_json, assessment_json, scanned_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (project, assessment) in rows {
                scanned_at = scanned_at.max(Some(project.scanned_at));
                let data_json = encode_json(project)?;
                let assessment_json = encode_json(assessment)?;
                stmt.execute(rusqlite::params![
                    project.id,
                    project.name,
                    project.path,
                    status_str(assessment.status),
                    assessment.score,
                    data_json,
                    assessment_json,
                    project.scanned_at,
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('last_scan_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![scanned_at.unwrap_or_else(now_secs).to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Returns projects sorted by assessment score descending; corrupt rows are skipped.
    pub fn load_snapshot(&self) -> Result<Vec<DashboardProject>, DbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT data_json, assessment_json FROM projects ORDER BY score DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let Ok((data_json, assessment_json)) = row else {
                continue;
            };
            let (Some(project), Some(assessment)) = (
                decode_json::<ProjectInfo>(&data_json),
                decode_json::<ProjectAssessment>(&assessment_json),
            ) else {
                continue;
            };
            result.push(DashboardProject {
                project,
                assessment,
            });
        }
        Ok(result)
    }

    /// Project details are indexed by id. A single insight needs no other snapshots or notes.
    pub fn load_project(&self, id: &str) -> Result<Option<DashboardProject>, DbError> {
        let row = self
            .conn
            .query_row(
                "SELECT data_json, assessment_json FROM projects WHERE id = ?1",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(project, assessment)| {
            Some(DashboardProject {
                project: decode_json(&project)?,
                assessment: decode_json(&assessment)?,
            })
        }))
    }

    /// Never mix the preview with a newer scan or an older truncated snapshot.
    pub fn load_todos(
        &self,
        id: &str,
        fingerprint: &str,
    ) -> Result<Option<Vec<TodoItem>>, DbError> {
        Ok(self.load_project(id)?.and_then(|item| {
            let project = item.project;
            (project.fingerprint == fingerprint && project.todos.len() == project.todo_count)
                .then_some(project.todos)
        }))
    }

    pub fn load_note(&self, id: &str) -> Result<Option<String>, DbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT content FROM notes WHERE project_id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn save_note(&self, project_id: &str, content: &str) -> Result<(), DbError> {
        if content.is_empty() {
            self.conn
                .execute("DELETE FROM notes WHERE project_id = ?1", [project_id])?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO notes (project_id, content, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(project_id) DO UPDATE SET
                content = excluded.content,
                updated_at = excluded.updated_at",
            rusqlite::params![project_id, content, now_secs()],
        )?;
        Ok(())
    }

    pub fn load_notes(&self) -> Result<HashMap<String, String>, DbError> {
        let mut stmt = self.conn.prepare("SELECT project_id, content FROM notes")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut notes = HashMap::new();
        for row in rows {
            let (id, content) = row?;
            notes.insert(id, content);
        }
        Ok(notes)
    }

    pub fn last_scan_at(&self) -> Result<Option<i64>, DbError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'last_scan_at'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.and_then(|v| v.parse::<i64>().ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDb {
        path: std::path::PathBuf,
    }

    impl TempDb {
        fn new(tag: &str) -> Self {
            let dir = ensure_cache_dir().expect("create cache dir");
            let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = dir.join(format!(
                "pulseboard-test-{}-{}-{}-{}.sqlite",
                tag,
                std::process::id(),
                nanos,
                n
            ));
            Self { path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let mut name = self.path.as_os_str().to_os_string();
                name.push(suffix);
                let _ = std::fs::remove_file(PathBuf::from(&name));
            }
        }
    }

    fn sample_project(id: &str, name: &str, scanned_at: i64) -> ProjectInfo {
        ProjectInfo {
            id: id.to_string(),
            name: name.to_string(),
            path: format!("D:/work/{name}"),
            markers: vec!["Cargo.toml".into()],
            git: super::super::model::GitInfo {
                is_repo: true,
                branch: Some("main".into()),
                dirty_files: 2,
                stash_count: 1,
                last_commit_time: Some(scanned_at - 3600),
                last_commit_message: Some("init".into()),
                ahead: 1,
                behind: 0,
                commits_30d: 7,
                head_hash: Some("abc1234".into()),
            },
            todos: vec![super::super::model::TodoItem {
                file: "src/main.rs".into(),
                line: 12,
                kind: "TODO".into(),
                content: "refactor".into(),
            }],
            todo_count: 1,
            structure: super::super::model::StructureInfo {
                languages: vec!["Rust".into(), "TypeScript".into()],
                tech_stack: vec!["Tauri".into()],
                has_readme: true,
                has_tests: true,
                dependencies: vec!["serde".into()],
                file_count: 42,
            },
            last_modified: Some(scanned_at - 60),
            fingerprint: "fp-123".into(),
            cached: false,
            scanned_at,
            error: None,
        }
    }

    fn sample_assessment(status: ProjectStatus, score: i32, reason: &str) -> ProjectAssessment {
        ProjectAssessment {
            status,
            status_label: status.label().to_string(),
            score,
            reasons: vec![reason.to_string()],
        }
    }

    /// Compare via JSON since the model types do not derive PartialEq.
    fn assert_json_eq<T: Serialize>(left: &T, right: &T) {
        assert_eq!(
            serde_json::to_value(left).unwrap(),
            serde_json::to_value(right).unwrap()
        );
    }

    #[test]
    fn open_idempotent_and_creates_schema() {
        let db = TempDb::new("schema");
        {
            let conn = Database::open(&db.path).expect("first open");
            let version: i32 = conn
                .conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(version, SCHEMA_VERSION);
            assert_eq!(conn.last_scan_at().unwrap(), None);
            assert!(conn.load_notes().unwrap().is_empty());
            assert!(conn.load_snapshot().unwrap().is_empty());
        }
        // Re-open must not fail or reset existing state.
        let conn = Database::open(&db.path).expect("second open");
        let version: i32 = conn
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let mut stmt = conn
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap();
        let tables: std::collections::HashSet<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert!(tables.contains("projects"));
        assert!(tables.contains("notes"));
        assert!(tables.contains("meta"));
    }

    #[test]
    fn snapshot_roundtrip_preserves_all_fields_and_order() {
        let db = TempDb::new("roundtrip");
        let conn = Database::open(&db.path).unwrap();
        let p1 = sample_project("id-1", "alpha", 1_700_000_100);
        let p2 = sample_project("id-2", "beta", 1_700_000_200);
        let a1 = sample_assessment(ProjectStatus::Attention, 90, "需要关注");
        let a2 = sample_assessment(ProjectStatus::Active, 20, "正常");
        conn.save_snapshot(
            &[p1.clone(), p2.clone()],
            &[
                ("id-1".into(), a1.clone()),
                ("id-2".into(), a2.clone()),
                (
                    "unused-id".into(),
                    sample_assessment(ProjectStatus::Stalled, 999, "unused"),
                ),
            ],
        )
        .unwrap();

        let loaded = conn.load_snapshot().unwrap();
        assert_eq!(loaded.len(), 2);
        assert_json_eq(&loaded[0].project, &p1);
        assert_json_eq(&loaded[0].assessment, &a1);
        assert_json_eq(&loaded[1].project, &p2);
        assert_json_eq(&loaded[1].assessment, &a2);
        assert!(loaded[0].project.git.is_repo);
        assert_eq!(loaded[0].project.todos.len(), 1);
        assert_eq!(loaded[0].project.structure.file_count, 42);
        assert_eq!(conn.last_scan_at().unwrap(), Some(1_700_000_200));
    }

    #[test]
    fn dashboard_keeps_complete_todos_and_reads_only_the_selected_project() {
        let db = TempDb::new("dashboard");
        let conn = Database::open(&db.path).unwrap();
        let mut project = sample_project("sample", "dashboard", 1_700_000_000);
        project.todos.resize(300, project.todos[0].clone());
        project.todo_count = project.todos.len();
        let item = DashboardProject {
            project,
            assessment: sample_assessment(ProjectStatus::Attention, 1095, "任务待处理"),
        };
        conn.save_dashboard(std::slice::from_ref(&item)).unwrap();
        conn.save_note("sample", "备注").unwrap();
        assert_json_eq(&conn.load_project("sample").unwrap().unwrap(), &item);
        assert_eq!(conn.load_note("sample").unwrap().as_deref(), Some("备注"));
        assert!(conn.load_note("missing").unwrap().is_none());
        assert!(conn.load_project("missing").unwrap().is_none());
        conn.save_dashboard(&[]).unwrap();
        assert!(conn.load_project("sample").unwrap().is_none());
        assert!(conn.load_note("sample").unwrap().is_some());
    }

    #[test]
    fn full_todo_list_requires_a_matching_complete_snapshot() {
        let db = TempDb::new("todos");
        let conn = Database::open(&db.path).unwrap();
        let mut project = sample_project("a", "sample", 1_700_000_000);
        project.todos.resize(300, project.todos[0].clone());
        project.todos[299].line = 987;
        project.todo_count = 300;
        conn.save_snapshot(std::slice::from_ref(&project), &[])
            .unwrap();
        let todos = conn.load_todos("a", "fp-123").unwrap().unwrap();
        assert_eq!(todos.len(), 300);
        assert_eq!(todos[299].line, 987);
        assert!(conn.load_todos("a", "previous").unwrap().is_none());
        assert!(conn.load_todos("other", "fp-123").unwrap().is_none());
        project.todos.truncate(30);
        conn.save_snapshot(&[project], &[]).unwrap();
        assert!(conn.load_todos("a", "fp-123").unwrap().is_none());
    }

    #[test]
    fn missing_assessment_uses_default() {
        let db = TempDb::new("default-assessment");
        let conn = Database::open(&db.path).unwrap();
        let p = sample_project("id-1", "alpha", 1_700_000_000);
        conn.save_snapshot(std::slice::from_ref(&p), &[]).unwrap();
        let loaded = conn.load_snapshot().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_json_eq(&loaded[0].project, &p);
        assert_eq!(loaded[0].assessment.status, ProjectStatus::Active);
        assert_eq!(loaded[0].assessment.score, 0);
        assert!(loaded[0].assessment.reasons.is_empty());
    }

    #[test]
    fn reopen_persists_notes_and_last_scan_at() {
        let db = TempDb::new("reopen");
        {
            let conn = Database::open(&db.path).unwrap();
            let p = sample_project("id-1", "alpha", 1_700_000_321);
            conn.save_snapshot(&[p], &[]).unwrap();
            conn.save_note("id-1", "M3 备注内容").unwrap();
        }
        let conn = Database::open(&db.path).unwrap();
        assert_eq!(conn.last_scan_at().unwrap(), Some(1_700_000_321));
        let notes = conn.load_notes().unwrap();
        assert_eq!(notes.get("id-1").map(String::as_str), Some("M3 备注内容"));
        conn.save_note("id-1", "更新后的备注").unwrap();
        assert_eq!(
            conn.load_notes().unwrap().get("id-1").map(String::as_str),
            Some("更新后的备注")
        );
    }

    #[test]
    fn clearing_a_note_deletes_only_that_row_across_restarts() {
        let db = TempDb::new("clear-note");
        {
            let conn = Database::open(&db.path).unwrap();
            conn.save_note("keep", "保留备注").unwrap();
            conn.save_note("clear", "即将删除").unwrap();
            conn.save_note("clear", "").unwrap();
            conn.save_note("clear", "").unwrap();
        }
        let conn = Database::open(&db.path).unwrap();
        assert_eq!(conn.load_note("clear").unwrap(), None);
        let notes = conn.load_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes["keep"], "保留备注");
    }

    #[test]
    fn save_snapshot_does_not_delete_notes() {
        let db = TempDb::new("keep-notes");
        let conn = Database::open(&db.path).unwrap();
        conn.save_note("id-1", "keep me").unwrap();
        conn.save_snapshot(&[sample_project("id-1", "alpha", 1_700_000_001)], &[])
            .unwrap();
        conn.save_snapshot(&[sample_project("id-2", "beta", 1_700_000_002)], &[])
            .unwrap();

        let notes = conn.load_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes.get("id-1").map(String::as_str), Some("keep me"));
        let projects = conn.load_snapshot().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].project.id, "id-2");
        assert_eq!(conn.last_scan_at().unwrap(), Some(1_700_000_002));
    }

    #[test]
    fn corrupt_json_rows_are_skipped() {
        let db = TempDb::new("corrupt");
        let conn = Database::open(&db.path).unwrap();
        let p = sample_project("good", "alpha", 1_700_000_500);
        conn.save_snapshot(std::slice::from_ref(&p), &[]).unwrap();

        conn.conn
            .execute(
                "INSERT INTO projects
                    (id, name, path, status, score, data_json, assessment_json, scanned_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    "bad-data",
                    "bad",
                    "D:/work/bad",
                    "active",
                    500_i32,
                    "{not valid json",
                    "{}",
                    1_700_000_501_i64
                ],
            )
            .unwrap();
        conn.conn
            .execute(
                "INSERT INTO projects
                    (id, name, path, status, score, data_json, assessment_json, scanned_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    "bad-assessment",
                    "bad2",
                    "D:/work/bad2",
                    "active",
                    400_i32,
                    encode_json(&p).unwrap(),
                    "{\"score\": \"oops\"}",
                    1_700_000_502_i64
                ],
            )
            .unwrap();

        let loaded = conn.load_snapshot().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_json_eq(&loaded[0].project, &p);
    }
}
