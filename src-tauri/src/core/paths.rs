use crate::core::model::AppConfig;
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
    let exe_dir = exe.parent().unwrap_or(Path::new("."));

    // When running via `cargo run`, the exe lives in <source>/target/{debug,release}.
    // Resolve to the source root (parent of src-tauri) rather than target/debug/cache.
    let is_dev_target = exe_dir
        .components()
        .any(|c| matches!(c.as_os_str().to_str(), Some("target")));
    if is_dev_target {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(source_root) = manifest_dir.parent() {
            return source_root.join("cache");
        }
    }

    exe_dir.join("cache")
}

pub fn config_path() -> PathBuf {
    cache_dir().join("config.json")
}

pub fn scan_cache_path() -> PathBuf {
    cache_dir().join("scan_cache.json")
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
            "警告：Pulseboard 数据目录位于系统盘（{}）。请将整个 Pulseboard 目录迁移到非 C 盘（如 D:\\Pulseboard），以免依赖系统盘并便于 portable 迁移。",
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
    let text = serde_json::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    std::fs::write(config_path(), text)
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
        match std::fs::canonicalize(&cleaned) {
            Ok(canon) => {
                let c = canon.to_string_lossy().replace('\\', "/");
                // Windows canonicalize yields \\?\C:\... prefix; strip it.
                let c = c.strip_prefix("//?/").unwrap_or(&c);
                return c.to_string();
            }
            Err(_) => s,
        }
    } else {
        s
    }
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
