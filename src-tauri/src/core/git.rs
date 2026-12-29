//! Strictly read-only Git metadata collection for a project directory.
//!
//! Every subprocess runs `git -C <path> --no-optional-locks ...` with
//! `GIT_OPTIONAL_LOCKS=0` and `GIT_CONFIG_NOSYSTEM=1`, a 5-second timeout,
//! hidden console window on Windows, and stderr discarded. Failures are
//! reported to the scanner without leaking paths or stderr. The repository is never
//! modified (no index refresh writes, no config writes, no git mutating verbs).

use crate::core::model::{CommitItem, GitInfo};
use std::io::Read;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const GIT_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Runs a read-only git command with a hard timeout; returns stdout on success.
///
/// Stdout is drained on a dedicated thread (avoiding pipe-buffer deadlocks), and
/// the main thread waits with `recv_timeout` so it can kill the child on timeout
/// without busy-polling (which suffers from coarse Windows timer granularity).
pub(crate) fn run_git(path: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(path)
        .arg("--no-optional-locks")
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        // A GUI/CLI launched from a Git hook may inherit a different worktree.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        // Never climb into an ancestor repository (e.g. when fixtures or a
        // project live inside another git working tree).
        .env("GIT_CEILING_DIRECTORIES", path.parent().unwrap_or(path))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let result = stdout.read_to_end(&mut buf).map(|_| buf);
        let _ = tx.send(result);
    });

    let bytes = match rx.recv_timeout(GIT_TIMEOUT) {
        Ok(Ok(bytes)) => bytes,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };

    match child.wait() {
        Ok(status) if status.success() => String::from_utf8(bytes).ok(),
        _ => None,
    }
}

struct StatusInfo {
    branch: Option<String>,
    head_hash: Option<String>,
    ahead: usize,
    behind: usize,
    dirty_files: usize,
    stash_count: usize,
}

/// Parses `status --porcelain=v2 --branch --show-stash -uall` output.
fn parse_status(text: &str) -> StatusInfo {
    let mut out = StatusInfo {
        branch: None,
        head_hash: None,
        ahead: 0,
        behind: 0,
        dirty_files: 0,
        stash_count: 0,
    };

    for line in text.lines() {
        if let Some(header) = line.strip_prefix("# ") {
            let mut parts = header.splitn(2, ' ');
            let key = parts.next().unwrap_or("");
            let value = parts.next().unwrap_or("").trim();
            match key {
                "branch.oid" => {
                    // `(initial)` or an all-zero OID means an unborn branch
                    // (no commits yet).
                    if !value.is_empty()
                        && value != "(initial)"
                        && !value.bytes().all(|b| b == b'0')
                    {
                        out.head_hash = Some(value.to_string());
                    }
                }
                "branch.head" => {
                    // `(detached)`, `(initial)` (unborn HEAD) and `(unknown)` are
                    // porcelain v2 placeholders rather than real branch names.
                    if !value.is_empty()
                        && value != "(detached)"
                        && value != "(initial)"
                        && value != "(unknown)"
                    {
                        out.branch = Some(value.to_string());
                    }
                }
                "branch.ab" => {
                    let mut ab = value.split_whitespace();
                    if let Some(a) = ab
                        .next()
                        .and_then(|s| s.strip_prefix('+'))
                        .and_then(|s| s.parse::<usize>().ok())
                    {
                        out.ahead = a;
                    }
                    if let Some(b) = ab
                        .next()
                        .and_then(|s| s.strip_prefix('-'))
                        .and_then(|s| s.parse::<usize>().ok())
                    {
                        out.behind = b;
                    }
                }
                "stash" => {
                    out.stash_count = value.parse::<usize>().unwrap_or(0);
                }
                _ => {}
            }
        } else if matches!(line.as_bytes(), [b'1' | b'2' | b'u' | b'?', b' ', ..]) {
            // Without -z, a type 2 rename/copy is ONE record containing both
            // names separated by a tab. Ignored paths (!) are not changes.
            out.dirty_files += 1;
        }
    }

    out
}

/// Parses `log -1 --format=%ct%x1f%s` output.
fn parse_last_commit(text: &str) -> (Option<i64>, Option<String>) {
    let line = text.lines().next().unwrap_or("");
    let mut parts = line.splitn(2, '\x1f');
    let time = parts.next().and_then(|s| s.trim().parse::<i64>().ok());
    let message = parts
        .next()
        .map(|s| s.trim_end_matches(['\r', '\n']))
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (time, message)
}

/// Collects Git metadata for `project_path` without ever writing to its repo.
///
/// Normally uses only 2 subprocesses: `status` (with `--show-stash`) covers
/// branch, OID, ahead/behind, dirty files and stash count; a single
/// `log --since=30.days` walk covers both the 30-day commit count and the newest
/// commit. Fallback calls handle older git versions, stale repos and unborn HEAD.
pub fn collect_git(project_path: &Path) -> GitInfo {
    collect_git_with_diagnostic(project_path).0
}

pub(crate) fn collect_git_with_diagnostic(project_path: &Path) -> (GitInfo, Option<&'static str>) {
    let status_text = match run_git(
        project_path,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--show-stash",
            "-uall",
        ],
    ) {
        Some(text) => text,
        None => return (GitInfo::default(), Some("Git 状态读取失败或超时")),
    };

    let status = parse_status(&status_text);
    let mut info = GitInfo {
        is_repo: true,
        branch: status.branch,
        dirty_files: status.dirty_files,
        stash_count: status.stash_count,
        ahead: status.ahead,
        behind: status.behind,
        head_hash: status.head_hash,
        ..Default::default()
    };

    // Git omits the stash header for an empty stash. If --show-stash was
    // unsupported, status itself would have failed.
    // If porcelain v2 gave no branch name (e.g. unborn `(initial)`), resolve it.
    if info.branch.is_none() && info.head_hash.is_none() {
        if let Some(out) = run_git(project_path, &["symbolic-ref", "--short", "HEAD"]) {
            let name = out.trim();
            if !name.is_empty() {
                info.branch = Some(name.to_string());
            }
        }
    }

    // An unborn HEAD (`(initial)` / all-zero OID) has no commits to inspect.
    let mut incomplete = false;
    if let Some(head) = info.head_hash.as_deref() {
        match run_git(
            project_path,
            &[
                "log",
                "--since=30.days",
                "--no-show-signature",
                "--no-notes",
                "--format=%ct%x1f%s",
                head,
            ],
        ) {
            Some(out) => {
                let mut lines = out.lines().filter(|l| !l.trim().is_empty());
                if let Some(first) = lines.next() {
                    info.commits_30d = 1 + lines.count();
                    let (time, message) = parse_last_commit(first);
                    info.last_commit_time = time;
                    info.last_commit_message = message;
                } else if let Some(out) = run_git(
                    project_path,
                    &["log", "-1", "--no-notes", "--format=%ct%x1f%s", head],
                ) {
                    // Newest commit is older than 30 days.
                    let (time, message) = parse_last_commit(&out);
                    info.last_commit_time = time;
                    info.last_commit_message = message;
                }
            }
            None => {
                // Fallback for git versions lacking `--no-show-signature`.
                if let Some(out) = run_git(
                    project_path,
                    &["log", "-1", "--no-notes", "--format=%ct%x1f%s", head],
                ) {
                    let (time, message) = parse_last_commit(&out);
                    info.last_commit_time = time;
                    info.last_commit_message = message;
                }
                if let Some(count) = run_git(
                    project_path,
                    &["rev-list", "--count", "--since=30.days", head],
                )
                .and_then(|out| out.trim().parse::<usize>().ok())
                {
                    info.commits_30d = count;
                } else {
                    incomplete = true;
                }
            }
        }
        incomplete |= info.last_commit_time.is_none();
    }

    (info, incomplete.then_some("Git 提交记录读取不完整"))
}

/// Parses `log -n <limit> --format=%H%x1f%h%x1f%an%x1f%ct%x1f%s` output.
/// The subject may itself contain a unit separator. Skip only malformed records.
fn parse_commits(text: &str) -> Vec<CommitItem> {
    let mut items = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(5, '\x1f');
        let full_hash = parts.next().unwrap_or("");
        let hash = parts.next().unwrap_or("");
        let author = parts.next().unwrap_or("");
        let time = parts
            .next()
            .and_then(|s| s.trim_end_matches('\r').parse::<i64>().ok());
        let message = parts.next();
        let (Some(time), Some(message)) = (time, message) else {
            continue;
        };
        if full_hash.is_empty() || hash.is_empty() {
            continue;
        }
        items.push(CommitItem {
            hash: hash.to_string(),
            full_hash: full_hash.to_string(),
            message: message.to_string(),
            author: author.to_string(),
            time,
        });
    }
    items
}

/// Returns the most recent commits (newest first) without modifying the repo.
/// `limit` is clamped to `1..=50`; non-git dirs and empty repos
/// all degrade to an empty vec.
pub fn recent_commits(project_path: &Path, limit: usize) -> Vec<CommitItem> {
    let limit = limit.clamp(1, 50);
    let limit_str = limit.to_string();
    let format = "--format=%H%x1f%h%x1f%an%x1f%ct%x1f%s";

    let out = match run_git(
        project_path,
        &[
            "log",
            "-n",
            &limit_str,
            "--no-show-signature",
            "--no-notes",
            format,
            "HEAD",
        ],
    ) {
        Some(out) => out,
        // Fallback for git versions lacking `--no-show-signature`.
        None => match run_git(
            project_path,
            &["log", "-n", &limit_str, "--no-notes", format, "HEAD"],
        ) {
            Some(out) => out,
            None => return Vec::new(),
        },
    };
    parse_commits(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::ensure_cache_dir;
    use std::fs;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    use tempfile::{Builder, TempDir};

    /// Creates a fixture repo under E:\Anoryn\Pulseboard\cache with local-only identity
    /// so tests never depend on global git config.
    fn fixture_repo() -> TempDir {
        let cache = ensure_cache_dir().expect("cache dir");
        let dir = Builder::new()
            .prefix("pb-git-")
            .tempdir_in(cache)
            .expect("temp fixture");
        run_fixture_git(dir.path(), &["init", "-q", "-b", "main"]);
        run_fixture_git(
            dir.path(),
            &["config", "--local", "user.name", "Pulseboard Test"],
        );
        run_fixture_git(
            dir.path(),
            &["config", "--local", "user.email", "test@pulseboard.local"],
        );
        dir
    }

    fn cache_tempdir(prefix: &str) -> TempDir {
        let cache = ensure_cache_dir().expect("cache dir");
        Builder::new()
            .prefix(prefix)
            .tempdir_in(cache)
            .expect("temp fixture")
    }

    fn run_fixture_git(path: &Path, args: &[&str]) -> String {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(path)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd.output().expect("fixture git command");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn non_git_dir_returns_is_repo_false() {
        let dir = cache_tempdir("pb-git-");
        let info = collect_git(dir.path());
        assert!(!info.is_repo);
        assert_eq!(info.branch, None);
        assert_eq!(info.dirty_files, 0);
        assert_eq!(info.stash_count, 0);
        assert_eq!(info.last_commit_time, None);
        assert_eq!(info.last_commit_message, None);
        assert_eq!(info.ahead, 0);
        assert_eq!(info.behind, 0);
        assert_eq!(info.commits_30d, 0);
        assert_eq!(info.head_hash, None);
    }

    #[test]
    fn empty_repo_reports_branch_and_untracked_file() {
        let dir = fixture_repo();
        fs::write(dir.path().join("notes.txt"), "hello\n").unwrap();

        let info = collect_git(dir.path());
        assert!(info.is_repo);
        assert_eq!(info.branch.as_deref(), Some("main"));
        assert_eq!(info.head_hash, None);
        assert_eq!(info.dirty_files, 1);
        assert_eq!(info.stash_count, 0);
        assert_eq!(info.last_commit_time, None);
        assert_eq!(info.last_commit_message, None);
        assert_eq!(info.ahead, 0);
        assert_eq!(info.behind, 0);
        assert_eq!(info.commits_30d, 0);
    }

    #[test]
    fn porcelain_v2_rename_is_one_record_and_one_change() {
        let dir = fixture_repo();
        let root = dir.path();
        run_fixture_git(root, &["config", "--local", "status.renames", "true"]);
        fs::write(root.join("old.txt"), "tracked\n").unwrap();
        run_fixture_git(root, &["add", "old.txt"]);
        run_fixture_git(root, &["commit", "-q", "-m", "before rename"]);
        run_fixture_git(root, &["mv", "old.txt", "new file.txt"]);
        let raw = run_git(root, &["status", "--porcelain=v2", "-uall"]).unwrap();
        assert_eq!(raw.lines().count(), 1, "{raw}");
        assert!(
            raw.starts_with("2 ") && raw.contains("new file.txt\told.txt"),
            "{raw}"
        );
        assert_eq!(collect_git(root).dirty_files, 1);
        assert_eq!(
            parse_status("1 M. path\n2 C. target\tsource\nu UU path\n? untracked\n! ignored\n")
                .dirty_files,
            4
        );
    }

    #[test]
    fn commit_subject_preserves_unit_separator_and_bad_rows_are_isolated() {
        let dir = fixture_repo();
        let subject = "中文\x1ftitle\x1fend";
        commit_at(dir.path(), "first", 1_700_000_000);
        commit_at(dir.path(), subject, 1_700_000_060);
        let items = recent_commits(dir.path(), 5);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].message, subject);
        assert_eq!(items[1].message, "first");
        assert_eq!(
            collect_git(dir.path()).last_commit_message.as_deref(),
            Some(subject)
        );
        let mixed = "malformed\nab12\x1fab\x1fA\x1f123\x1fok\ninvalid\n";
        assert_eq!(parse_commits(mixed)[0].message, "ok");
    }

    #[test]
    fn collects_commit_stash_untracked_and_counts() {
        let dir = fixture_repo();
        fs::write(dir.path().join("tracked.txt"), "v1\n").unwrap();
        run_fixture_git(dir.path(), &["add", "tracked.txt"]);
        run_fixture_git(dir.path(), &["commit", "-q", "-m", "Initial commit"]);

        // Stash one modified file and leave one untracked file dirty.
        fs::write(dir.path().join("tracked.txt"), "v2\n").unwrap();
        run_fixture_git(dir.path(), &["stash", "push", "-q", "-m", "wip"]);
        fs::write(dir.path().join("untracked.txt"), "new\n").unwrap();

        let before = time::UtcDateTime::now().unix_timestamp();
        let info = collect_git(dir.path());
        let after = time::UtcDateTime::now().unix_timestamp();

        assert!(info.is_repo);
        assert_eq!(info.branch.as_deref(), Some("main"));
        assert_eq!(info.dirty_files, 1);
        assert_eq!(info.stash_count, 1);
        assert_eq!(info.last_commit_message.as_deref(), Some("Initial commit"));
        let ts = info.last_commit_time.expect("last commit time");
        assert!((before - 5..=after + 5).contains(&ts));
        assert_eq!(info.ahead, 0);
        assert_eq!(info.behind, 0);
        assert_eq!(info.commits_30d, 1);
        assert!(info
            .head_hash
            .as_deref()
            .is_some_and(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())));
    }

    #[test]
    fn reads_ahead_and_behind() {
        let dir = fixture_repo();
        let remote = cache_tempdir("pb-git-remote-");
        run_fixture_git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
        let remote_str = remote.path().to_string_lossy().into_owned();

        fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        run_fixture_git(dir.path(), &["add", "a.txt"]);
        run_fixture_git(dir.path(), &["commit", "-q", "-m", "first"]);
        run_fixture_git(dir.path(), &["remote", "add", "origin", &remote_str]);
        run_fixture_git(dir.path(), &["push", "-q", "-u", "origin", "main"]);

        let info = collect_git(dir.path());
        assert_eq!((info.ahead, info.behind), (0, 0));

        run_fixture_git(
            dir.path(),
            &["commit", "-q", "--allow-empty", "-m", "second"],
        );
        let info = collect_git(dir.path());
        assert_eq!((info.ahead, info.behind), (1, 0));
        assert_eq!(info.commits_30d, 2);

        // Move origin/main to the second commit, then rewind local main.
        run_fixture_git(dir.path(), &["push", "-q", "origin", "main"]);
        run_fixture_git(dir.path(), &["reset", "-q", "--hard", "HEAD~1"]);
        let info = collect_git(dir.path());
        assert_eq!((info.ahead, info.behind), (0, 1));
    }

    #[test]
    fn detached_head_leaves_branch_none() {
        let dir = fixture_repo();
        fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        run_fixture_git(dir.path(), &["add", "a.txt"]);
        run_fixture_git(dir.path(), &["commit", "-q", "-m", "detach test"]);
        run_fixture_git(dir.path(), &["checkout", "-q", "--detach", "HEAD"]);

        let info = collect_git(dir.path());
        assert!(info.is_repo);
        assert_eq!(info.branch, None);
        assert!(info.head_hash.is_some());
    }

    #[test]
    fn stale_commit_keeps_last_commit_with_zero_recent_commits() {
        let dir = fixture_repo();
        fs::write(dir.path().join("old.txt"), "old\n").unwrap();
        run_fixture_git(dir.path(), &["add", "old.txt"]);

        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(dir.path())
            .args(["commit", "-q", "-m", "Old commit"])
            .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00+00:00")
            .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00+00:00")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );

        let info = collect_git(dir.path());
        assert_eq!(info.commits_30d, 0);
        assert_eq!(info.last_commit_message.as_deref(), Some("Old commit"));
        assert_eq!(info.last_commit_time, Some(1_577_836_800));
    }

    #[test]
    fn collection_does_not_modify_git_index() {
        let dir = fixture_repo();
        fs::write(dir.path().join("tracked.txt"), "v1\n").unwrap();
        run_fixture_git(dir.path(), &["add", "tracked.txt"]);
        run_fixture_git(dir.path(), &["commit", "-q", "-m", "index check"]);
        fs::write(dir.path().join("untracked.txt"), "u\n").unwrap();

        let index = dir.path().join(".git").join("index");
        let before_bytes = fs::read(&index).unwrap();
        let before_mtime = fs::metadata(&index).unwrap().modified().unwrap();

        for _ in 0..3 {
            let info = collect_git(dir.path());
            assert!(info.is_repo);
        }

        assert_eq!(before_bytes, fs::read(&index).unwrap());
        assert_eq!(
            before_mtime,
            fs::metadata(&index).unwrap().modified().unwrap()
        );
    }

    fn commit_at(path: &Path, message: &str, timestamp: i64) {
        let date = format!("@{} +0000", timestamp);
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(path)
            .args(["commit", "-q", "--allow-empty", "-m", message])
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn recent_commits_returns_newest_first_with_fields() {
        let dir = fixture_repo();
        let base = 1_700_000_000;
        for i in 0..4 {
            commit_at(dir.path(), &format!("commit {}", i), base + i * 60);
        }

        let commits = recent_commits(dir.path(), 3);
        assert_eq!(commits.len(), 3);
        for (idx, expected) in (1..=3).rev().enumerate() {
            let item = &commits[idx];
            assert_eq!(item.message, format!("commit {}", expected));
            assert_eq!(item.author, "Pulseboard Test");
            assert_eq!(item.time, base + expected * 60);
            assert_eq!(item.full_hash.len(), 40);
            assert!(item.full_hash.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(item.full_hash.starts_with(&item.hash));
            assert_eq!(
                run_fixture_git(dir.path(), &["rev-parse", &item.hash]).trim(),
                item.full_hash
            );
        }

        // Limit is clamped to 1..=50.
        assert_eq!(recent_commits(dir.path(), 0).len(), 1);
        assert_eq!(recent_commits(dir.path(), 100).len(), 4);
    }

    #[test]
    fn recent_commits_returns_empty_for_non_git_and_empty_repo() {
        let non_git = cache_tempdir("pb-git-");
        assert!(recent_commits(non_git.path(), 5).is_empty());

        let empty = fixture_repo();
        fs::write(empty.path().join("notes.txt"), "hello\n").unwrap();
        assert!(recent_commits(empty.path(), 5).is_empty());
    }
}
