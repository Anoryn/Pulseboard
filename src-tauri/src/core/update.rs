use crate::core::model::UpdateInfo;
use serde::Deserialize;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RELEASES_URL: &str = "https://api.github.com/repos/Anoryn/Pulseboard/releases/latest";
const RELEASE_PREFIX: &str = "https://github.com/Anoryn/Pulseboard/releases/";
const MAX_BODY: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);
const CACHE_TTL_SECS: i64 = 600;
const USER_AGENT: &str = concat!("Pulseboard/", env!("CARGO_PKG_VERSION"));
const NETWORK_ERROR: &str = "暂时无法检查更新，请稍后重试。";
const RATE_LIMIT_ERROR: &str = "检查更新过于频繁，请稍后重试。";
const NO_RELEASE_ERROR: &str = "暂无已发布的版本。";

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Short-lived cache so repeated UI clicks do not hammer the releases API.
#[derive(Debug, Default, Clone)]
pub struct UpdateCache(Arc<Mutex<Option<(i64, UpdateInfo)>>>);

impl UpdateCache {
    fn cached(&self, now: i64) -> Option<UpdateInfo> {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (checked_at, info) = guard.as_ref()?;
        (now - *checked_at < CACHE_TTL_SECS).then(|| info.clone())
    }

    fn store(&self, info: UpdateInfo) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((info.checked_at, info));
    }
}

fn releases_url() -> String {
    #[cfg(feature = "e2e")]
    if let Ok(url) = std::env::var("PULSEBOARD_RELEASES_URL") {
        if !url.trim().is_empty() {
            return url;
        }
    }
    RELEASES_URL.to_owned()
}

/// Parse `v1.2.3`, `1.2`, or `1.2.3-rc1` into a comparable numeric version.
pub fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = match parts.next() {
        Some(value) => value.parse().ok()?,
        None => 0,
    };
    let patch = match parts.next() {
        Some(value) => value.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn parse_release(body: &str, current: &str) -> Result<UpdateInfo, String> {
    let release: Release = serde_json::from_str(body).map_err(|_| NETWORK_ERROR.to_owned())?;
    if release.draft || release.prerelease || !release.html_url.starts_with(RELEASE_PREFIX) {
        return Err(NETWORK_ERROR.to_owned());
    }
    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();
    let latest = parse_version(&latest_version).ok_or_else(|| NETWORK_ERROR.to_owned())?;
    let current_version = current.trim().to_owned();
    let base = parse_version(&current_version).unwrap_or((0, 0, 0));
    Ok(UpdateInfo {
        current_version,
        latest_version,
        update_available: latest > base,
        release_url: release.html_url,
        checked_at: time::UtcDateTime::now().unix_timestamp(),
    })
}

fn fetch_release(current: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(USER_AGENT)
        .build()
        .map_err(|_| NETWORK_ERROR.to_owned())?;
    let response = client
        .get(releases_url())
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|_| NETWORK_ERROR.to_owned())?;
    match response.status().as_u16() {
        404 => return Err(NO_RELEASE_ERROR.to_owned()),
        429 => return Err(RATE_LIMIT_ERROR.to_owned()),
        status if !(200..300).contains(&status) => return Err(NETWORK_ERROR.to_owned()),
        _ => {}
    }
    let mut body = Vec::new();
    response
        .take((MAX_BODY + 1) as u64)
        .read_to_end(&mut body)
        .map_err(|_| NETWORK_ERROR.to_owned())?;
    if body.len() > MAX_BODY {
        return Err(NETWORK_ERROR.to_owned());
    }
    let text = std::str::from_utf8(&body).map_err(|_| NETWORK_ERROR.to_owned())?;
    parse_release(text, current)
}

/// Check GitHub Releases for a newer stable version. All failures are mapped
/// to fixed messages so no URL, response body or native error reaches the UI.
pub fn check_for_update(
    force: bool,
    cache: &UpdateCache,
    current: &str,
) -> Result<UpdateInfo, String> {
    let now = time::UtcDateTime::now().unix_timestamp();
    if !force {
        if let Some(info) = cache.cached(now) {
            return Ok(info);
        }
    }
    let info = fetch_release(current)?;
    cache.store(info.clone());
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/{tag}","draft":false,"prerelease":false}}"#
        )
    }

    #[test]
    fn version_comparison_uses_numeric_components() {
        assert_eq!(parse_version("v1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_version("V1.2-rc1"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.0.0+build.7"), Some((1, 0, 0)));
        assert_eq!(parse_version("1.0.0.1"), None);
        assert_eq!(parse_version("latest"), None);
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
        assert_eq!(parse_version("v1.0.0-beta"), parse_version("1.0.0"));
    }

    #[test]
    fn parse_release_filters_unstable_and_unsafe_urls() {
        let info = parse_release(&release("v1.2.0"), "1.0.0").unwrap();
        assert_eq!(info.latest_version, "1.2.0");
        assert_eq!(info.current_version, "1.0.0");
        assert!(info.update_available);
        let info = parse_release(&release("v1.0.0"), "1.0.0").unwrap();
        assert!(!info.update_available);
        assert!(
            !parse_release(&release("v1.2.0"), "1.3.0")
                .unwrap()
                .update_available
        );
        for body in [
            r#"{"tag_name":"v2.0.0","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/v2.0.0","prerelease":true}"#,
            r#"{"tag_name":"v2.0.0","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/v2.0.0","draft":true}"#,
            r#"{"tag_name":"v2.0.0","html_url":"https://example.org/evil"}"#,
            r#"{"tag_name":"bad","html_url":"https://github.com/Anoryn/Pulseboard/releases/tag/bad"}"#,
            "{",
        ] {
            assert_eq!(parse_release(body, "1.0.0"), Err(NETWORK_ERROR.to_owned()));
        }
    }

    #[test]
    fn update_cache_expires_and_force_bypasses_it() {
        let cache = UpdateCache::default();
        let now = time::UtcDateTime::now().unix_timestamp();
        let info = UpdateInfo {
            current_version: "1.0.0".into(),
            latest_version: "1.1.0".into(),
            update_available: true,
            release_url: "https://github.com/Anoryn/Pulseboard/releases/tag/v1.1.0".into(),
            checked_at: now,
        };
        cache.store(info.clone());
        assert_eq!(cache.cached(now + 599), Some(info));
        assert_eq!(cache.cached(now + 600), None);
    }
}
