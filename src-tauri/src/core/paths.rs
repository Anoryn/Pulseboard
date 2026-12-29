use crate::core::model::AppConfig;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Shared data directory for the desktop app and CLI:
/// - `PULSEBOARD_CACHE` override (used by tests / explicit relocation)
/// - dev builds (exe under `target/`): `<source root>/cache`
/// - Windows Program Files: `%LOCALAPPDATA%/Pulseboard/cache`
/// - portable builds: `<exe dir>/cache`
pub fn cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("PULSEBOARD_CACHE") {
        if !override_dir.trim().is_empty() {
            return std::path::absolute(&override_dir)
                .unwrap_or_else(|_| PathBuf::from(override_dir));
        }
    }

    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    cache_for_exe(&exe, Path::new(env!("CARGO_MANIFEST_DIR")))
}

fn cache_for_exe(exe: &Path, manifest: &Path) -> PathBuf {
    let dir = exe.parent().unwrap_or(Path::new("."));
    // A portable copy may also have a directory named "target" in its path.
    // Only the actual Cargo output directories share the development cache.
    let target = manifest.join("target");
    for profile in ["debug", "release"] {
        let output = target.join(profile);
        if dir == output || dir == output.join("deps") {
            return manifest.parent().unwrap_or(manifest).join("cache");
        }
    }
    #[cfg(windows)]
    if let Some(cache) = installed_cache(dir) {
        return cache;
    }
    dir.join("cache")
}

#[cfg(windows)]
fn installed_cache(dir: &Path) -> Option<PathBuf> {
    // The MSI installs per machine. Never select a shared directory based on
    // whether this launch happens to have administrator privileges.
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let dir = PathBuf::from(regular_path(dir.to_str()?).to_ascii_lowercase());
    let installed = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|root| Path::new(root).is_absolute())
        .any(|root| dir.starts_with(root.to_ascii_lowercase()));
    (installed && local.is_absolute()).then(|| local.join("Pulseboard").join("cache"))
}

pub fn config_path() -> PathBuf {
    cache_dir().join("config.json")
}

pub fn scan_cache_path() -> PathBuf {
    cache_dir().join("scan_cache.json")
}

pub fn rules_path() -> PathBuf {
    cache_dir().join("rules.json")
}

pub fn db_path() -> PathBuf {
    cache_dir().join("pulseboard.sqlite")
}

pub fn ensure_cache_dir() -> std::io::Result<PathBuf> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Returns a visible warning when the data directory resides on the C: drive.
pub fn system_drive_warning() -> Option<String> {
    let dir = cache_dir();
    let start = dir.components().next()?.as_os_str().to_str()?;
    if start.eq_ignore_ascii_case("C:") {
        Some("数据保存在 C 盘。如需迁移，请退出应用，复制数据目录并设置 PULSEBOARD_CACHE。".into())
    } else {
        None
    }
}

pub fn valid_interval(seconds: u64) -> bool {
    seconds == 0 || (10..=86_400).contains(&seconds)
}

// Only absence means first run. Treat malformed or inaccessible files as
// recoverable errors rather than overwriting them with application defaults.
fn config_bytes(path: &Path) -> io::Result<Vec<u8>> {
    match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(b"{}".to_vec()),
        other => other,
    }
}

/// Serde also accepts positional arrays for structs. An empty array with
/// `#[serde(default)]` would otherwise be treated as a fresh configuration.
pub(super) fn decode_settings<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "设置文件必须是 JSON 对象",
        ));
    }
    Ok(serde_json::from_slice(bytes)?)
}

fn decode_config(bytes: &[u8]) -> io::Result<(AppConfig, bool)> {
    let mut config: AppConfig = decode_settings(bytes)?;
    let corrected = !valid_interval(config.refresh_interval_sec);
    if corrected {
        config.refresh_interval_sec = config.refresh_interval_sec.clamp(10, 86_400);
    }
    Ok((config, corrected))
}

pub fn read_config() -> io::Result<(AppConfig, bool)> {
    decode_config(&config_bytes(&config_path())?)
}

pub fn load_config() -> Result<AppConfig, String> {
    let (config, corrected) = read_config().map_err(|e| format!("无法读取配置：{e}"))?;
    if corrected {
        eprintln!(
            "刷新间隔超出范围，暂按 {} 秒运行",
            config.refresh_interval_sec
        );
    }
    Ok(config)
}

// Keep the lock file in place. Dropping the handle releases the OS lock,
// including when the process exits abnormally.
fn exclusive(path: &Path, busy: &str) -> Result<File, String> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => busy.to_owned(),
        std::fs::TryLockError::Error(err) => err.to_string(),
    })?;
    Ok(lock)
}

pub fn begin_scan() -> Result<File, String> {
    let dir = ensure_cache_dir().map_err(|e| e.to_string())?;
    exclusive(&dir.join("scan.lock"), "扫描正在进行中，请稍后重试")
}

pub struct ConfigEdit {
    _lock: File,
    path: PathBuf,
    original: Vec<u8>,
    pub config: AppConfig,
}

impl ConfigEdit {
    pub fn begin() -> Result<Self, String> {
        Self::at(&ensure_cache_dir().map_err(|e| e.to_string())?)
    }

    fn at(dir: &Path) -> Result<Self, String> {
        let lock = exclusive(&dir.join("config.lock"), "配置已变化，请刷新后重试")?;
        let path = dir.join("config.json");
        let original = config_bytes(&path).map_err(|e| format!("无法读取配置：{e}"))?;
        let (config, _) = decode_config(&original).map_err(|e| format!("无法读取配置：{e}"))?;
        Ok(Self {
            _lock: lock,
            path,
            original,
            config,
        })
    }

    pub fn save(&self) -> Result<(), String> {
        if !valid_interval(self.config.refresh_interval_sec) {
            return Err("刷新间隔必须为 0 或 10 到 86400 秒".into());
        }
        // Keep unknown settings and historical JSON notes untouched. All live
        // note writes go to SQLite, even when the caller passes a dashboard.
        let mut document: serde_json::Value =
            serde_json::from_slice(&self.original).map_err(|e| e.to_string())?;
        let current = serde_json::to_value(&self.config).map_err(|e| e.to_string())?;
        for key in ["roots", "ignore", "rules", "ai", "refresh_interval_sec"] {
            if let (Some(original), Some(new)) =
                (document[key].as_object_mut(), current[key].as_object())
            {
                original.extend(new.clone());
            } else {
                document[key] = current[key].clone();
            }
        }
        let bytes = serde_json::to_vec_pretty(&document).map_err(|e| e.to_string())?;
        if config_bytes(&self.path).map_err(|e| e.to_string())? != self.original {
            return Err("配置已变化，请刷新后重试".into());
        }
        write_atomic(&self.path, &bytes).map_err(|e| e.to_string())
    }
}

/// Log only fixed event identifiers. Never persist command arguments, raw
/// native errors, file names, model text or note contents in this log.
pub fn log_event(event: &'static str) {
    let _ = append_event(&cache_dir().join("logs"), event);
}

fn append_event(dir: &Path, event: &str) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("pulseboard.log");
    if path.metadata().is_ok_and(|meta| meta.len() >= 1024 * 1024) {
        std::fs::rename(&path, dir.join("pulseboard.previous.log"))?;
    }
    let mut file = File::options().create(true).append(true).open(path)?;
    let timestamp = time::UtcDateTime::now()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(io::Error::other)?;
    let entry = serde_json::json!({"time": timestamp, "event": event});
    file.write_all(format!("{entry}\n").as_bytes())
}

/// Concurrent readers see either complete version, even during a background scan.
/// Keep the temporary file on the same volume, inside the portable data directory.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

/// Convert verbatim paths from Windows canonicalize, including network shares.
pub fn regular_path(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}

/// Normalize a Windows path for stable identity and JSON output.
pub fn normalize_path(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let cleaned: PathBuf = abs.components().collect();
    let s = cleaned.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        // Canonicalize letter case where possible (Windows paths are case-insensitive).
        if let Ok(canon) = std::fs::canonicalize(&cleaned) {
            return regular_path(&canon.to_string_lossy()).replace('\\', "/");
        }
    }
    s
}

/// Short stable hash (hex) used as project id.
pub fn stable_id(normalized_path: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let lower = normalized_path.to_lowercase();
    for b in lower.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_interval_is_clamped_on_read_and_rejected_on_invalid_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        for (input, effective) in [
            (0, 0),
            (1, 10),
            (9, 10),
            (10, 10),
            (86_400, 86_400),
            (86_401, 86_400),
            (u64::MAX, 86_400),
        ] {
            let bytes =
                serde_json::to_vec(&serde_json::json!({"refresh_interval_sec":input})).unwrap();
            let (config, corrected) = decode_config(&bytes).unwrap();
            assert_eq!(corrected, input != effective);
            assert_eq!(config.refresh_interval_sec, effective);
            std::fs::write(&path, &bytes).unwrap();
            let mut edit = ConfigEdit::at(dir.path()).unwrap();
            edit.config.refresh_interval_sec = input;
            assert_eq!(edit.save().is_ok(), !corrected);
            if corrected {
                assert_eq!(std::fs::read(&path).unwrap(), bytes);
            }
        }
    }

    #[test]
    fn config_edit_preserves_legacy_notes_and_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let original = serde_json::json!({
            "notes": {"legacy": "original"},
            "ignore": {"names": ["vendor"], "future": 1},
            "ai": {"port": 8080, "extra": true},
            "extension": {"custom": true}
        });
        std::fs::write(&path, original.to_string()).unwrap();
        let mut edit = ConfigEdit::at(dir.path()).unwrap();
        edit.config.notes = [("live".into(), "from dashboard".into())].into();
        edit.config.roots.push("D:/test".into());
        edit.save().unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["notes"], original["notes"]);
        assert_eq!(saved["extension"], original["extension"]);
        assert_eq!(saved["ignore"]["names"], original["ignore"]["names"]);
        assert_eq!(saved["ignore"]["future"], 1);
        assert_eq!(saved["ai"]["extra"], true);
        assert_eq!(saved["ai"]["port"], 8080);
        assert_eq!(saved["roots"][0], "D:/test");
    }

    #[test]
    fn config_edit_does_not_overwrite_bad_or_externally_changed_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let edit = ConfigEdit::at(dir.path()).unwrap();
        assert!(ConfigEdit::at(dir.path()).is_err());
        let other = r#"{"roots":["D:/changed"]}"#;
        std::fs::write(&path, other).unwrap();
        assert!(edit.save().unwrap_err().starts_with("配置已变化"));
        drop(edit);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        assert_eq!(
            ConfigEdit::at(dir.path()).unwrap().config.roots,
            ["D:/changed"]
        );
        for invalid in ["{", "[]", "null", r#"{"refresh_interval_sec":-1}"#] {
            std::fs::write(&path, invalid).unwrap();
            assert!(ConfigEdit::at(dir.path()).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
        }
    }

    #[test]
    fn scan_lock_is_exclusive_per_cache_and_released_by_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan.lock");
        let guard = exclusive(&path, "busy").unwrap();
        assert_eq!(exclusive(&path, "busy").unwrap_err(), "busy");
        let _config_edit = ConfigEdit::at(dir.path()).unwrap();
        drop(guard);
        assert!(exclusive(&path, "busy").is_ok());
    }

    #[test]
    fn event_log_rotates_and_writes_only_structured_event_and_time() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("pulseboard.log");
        let previous = dir.path().join("pulseboard.previous.log");
        std::fs::write(&previous, "older").unwrap();
        File::create(&log).unwrap().set_len(1024 * 1024).unwrap();
        append_event(dir.path(), "scan.failed").unwrap();
        assert_eq!(previous.metadata().unwrap().len(), 1024 * 1024);
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(log).unwrap()).unwrap();
        assert_eq!(record.as_object().unwrap().len(), 2);
        assert_eq!(record["event"], "scan.failed");
        assert!(record["time"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn only_cargo_outputs_share_the_source_cache() {
        let manifest = Path::new("src-tauri");
        for location in ["target/debug", "target/debug/deps", "target/release"] {
            let exe = manifest.join(location).join("pulseboard.exe");
            assert_eq!(cache_for_exe(&exe, manifest), Path::new("cache"));
        }
        for dir in [
            "target/apps",
            "src-tauri/target/release/bundle",
            "copy/target/debug",
        ] {
            let dir = Path::new(dir);
            let exe = dir.join("pulseboard.exe");
            assert_eq!(cache_for_exe(&exe, manifest), dir.join("cache"));
        }
    }

    #[test]
    fn verbatim_unc_paths_stay_absolute() {
        assert_eq!(
            regular_path(r"\\?\UNC\server\repo\src"),
            r"\\server\repo\src"
        );
        assert_eq!(regular_path(r"\\?\E:\work"), r"E:\work");
        assert_eq!(regular_path(r"\\server\repo"), r"\\server\repo");
    }

    #[test]
    fn atomic_replacement_cleans_up_after_a_failed_persist() {
        let dir = tempfile::tempdir_in(ensure_cache_dir().unwrap()).unwrap();
        let path = dir.path().join("data.json");
        write_atomic(&path, b"[1, 2, 3]").unwrap();
        write_atomic(&path, b"[]").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
        let blocked = dir.path().join("directory");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_atomic(&blocked, b"test").is_err());
        assert!(blocked.is_dir());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
