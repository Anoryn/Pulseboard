use crate::core::model::AppConfig;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Portable cache directory:
/// - `PULSEBOARD_CACHE` override (used by tests / explicit relocation)
/// - dev builds (exe under `target/`): `<source root>/cache`
/// - packaged builds: `<exe dir>/cache`
pub fn cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("PULSEBOARD_CACHE") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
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
    dir.join("cache")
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

/// Returns a visible warning when the application or its cache resides on the C: drive.
pub fn system_drive_warning() -> Option<String> {
    let dir = cache_dir();
    let start = dir.components().next()?.as_os_str().to_str()?;
    if start.eq_ignore_ascii_case("C:") {
        Some(format!(
            "警告：Pulseboard 数据目录位于系统盘（{}）。请将整个 Pulseboard 目录迁移到非 C 盘（如 E:\\Anoryn\\Pulseboard），以免依赖系统盘并便于 portable 迁移。",
            dir.display()
        ))
    } else {
        None
    }
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(config: &AppConfig) -> std::io::Result<()> {
    ensure_cache_dir()?;
    let bytes = serde_json::to_vec_pretty(config).map_err(std::io::Error::other)?;
    write_atomic(&config_path(), &bytes)
}

/// Concurrent readers see either complete version, even during a background scan.
/// Keep the temporary file on the same volume, inside the portable data directory.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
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
