//! Once-a-day check for a newer GitHub release. It runs only at startup
//! (or when the user turns it on), never polls while the editor is open,
//! and only ever opens the release page; it never downloads anything.
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const HOST: &str = "api.github.com";
const LATEST: &str = "/repos/Gimbuhh/simple-video-editor/releases/latest";
/// The project page that **… > GitHub** opens.
pub const REPOSITORY: &str = "https://github.com/Gimbuhh/Simple-Video-Editor";
/// Release pages the notice may open.
const RELEASES: &str = "https://github.com/Gimbuhh/simple-video-editor/releases/";
pub const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateState {
    pub enabled: bool,
    /// Seconds since 1970 of the last successful check.
    pub checked: u64,
    pub latest: Option<Release>,
    pub skipped: Option<String>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            enabled: true,
            checked: 0,
            latest: None,
            skipped: None,
        }
    }
}

pub fn state_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SVE_UPDATE_STATE_PATH")
        && !path.is_empty()
    {
        return Some(PathBuf::from(path));
    }
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("SimpleVideoEditor")
            .join("updates.json")
    })
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl UpdateState {
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Self::default();
        };
        let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_owned);
        Self {
            enabled: value
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            checked: value.get("checked").and_then(|v| v.as_u64()).unwrap_or(0),
            latest: text("latest")
                .zip(text("url"))
                .and_then(|(version, url)| release(&version, &url)),
            skipped: text("skipped"),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::json!({
            "enabled": self.enabled,
            "checked": self.checked,
            "latest": self.latest.as_ref().map(|r| r.version.clone()),
            "url": self.latest.as_ref().map(|r| r.url.clone()),
            "skipped": self.skipped,
        });
        let tmp = path.with_extension(format!("{}.tmp", project_store::unique_id()));
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(&json).map_err(std::io::Error::other)?,
        )?;
        platform_windows::replace_file(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// A check is due when enabled and the last success is a day old (or in the future).
    pub fn due(&self, now: u64) -> bool {
        self.enabled && (now < self.checked || now - self.checked >= INTERVAL.as_secs())
    }

    /// The release to tell the user about, if any.
    pub fn notice(&self, current: &str) -> Option<&Release> {
        self.latest.as_ref().filter(|r| {
            self.enabled
                && newer(&r.version, current)
                && self.skipped.as_deref() != Some(r.version.as_str())
        })
    }
}

fn release(version: &str, url: &str) -> Option<Release> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    // GitHub reports the repository's own capitalization (Simple-Video-Editor).
    let ours = url
        .get(..RELEASES.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(RELEASES));
    (crate::startup::parse_semver(version).is_some() && ours).then(|| Release {
        version: version.to_owned(),
        url: url.to_owned(),
    })
}

pub fn newer(candidate: &str, current: &str) -> bool {
    match (
        crate::startup::parse_semver(candidate),
        crate::startup::parse_semver(current),
    ) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

/// Reads GitHub's "latest release" response (which already excludes drafts
/// and pre-releases).
pub fn parse_latest(body: &[u8]) -> Result<Release, String> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("Unreadable release data: {e}"))?;
    if value.get("draft").and_then(|v| v.as_bool()) == Some(true)
        || value.get("prerelease").and_then(|v| v.as_bool()) == Some(true)
    {
        return Err("The latest release is not final".into());
    }
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    release(tag, url).ok_or_else(|| format!("Unexpected release \"{tag}\""))
}

/// Asks GitHub for the latest release. Blocking; run it off the UI thread.
pub fn check() -> Result<Release, String> {
    let agent = format!("SimpleVideoEditor/{}", env!("CARGO_PKG_VERSION"));
    let (status, body) = platform_windows::https_get(
        HOST,
        LATEST,
        &agent,
        "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
        10_000,
        1024 * 1024,
    )
    .map_err(|e| format!("Update check failed: {e}"))?;
    if status != 200 {
        return Err(format!("Update check failed: HTTP {status}"));
    }
    parse_latest(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, url: &str, prerelease: bool) -> Vec<u8> {
        serde_json::json!({"tag_name": tag, "html_url": url, "draft": false, "prerelease": prerelease})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn reads_only_final_releases_on_this_repository() {
        let url = "https://github.com/Gimbuhh/simple-video-editor/releases/tag/v1.4.0";
        assert_eq!(
            parse_latest(&release_json("v1.4.0", url, false)),
            Ok(Release {
                version: "1.4.0".into(),
                url: url.into()
            })
        );
        assert!(parse_latest(&release_json("v1.4.0", url, true)).is_err());
        let canonical = "https://github.com/Gimbuhh/Simple-Video-Editor/releases/tag/v1.4.0";
        assert!(parse_latest(&release_json("v1.4.0", canonical, false)).is_ok());
        assert!(parse_latest(&release_json("nightly", url, false)).is_err());
        assert!(
            parse_latest(&release_json(
                "v1.4.0",
                "https://example.com/releases/tag/v1.4.0",
                false
            ))
            .is_err()
        );
        assert!(parse_latest(b"not json").is_err());
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.3.0"));
        assert!(!newer("1.3.0", "1.3.0"));
        assert!(!newer("1.2.9", "1.3.0"));
        assert!(!newer("garbage", "1.3.0"));
    }

    #[test]
    fn checks_once_a_day_and_respects_skip_and_off() {
        let mut state = UpdateState::default();
        assert!(state.due(1_000_000));
        state.checked = 1_000_000;
        assert!(!state.due(1_000_000 + 3600));
        assert!(state.due(1_000_000 + INTERVAL.as_secs()));
        assert!(
            state.due(999_000),
            "a clock set back must not block checks forever"
        );
        state.latest = Some(Release {
            version: "1.4.0".into(),
            url: format!("{RELEASES}tag/v1.4.0"),
        });
        assert!(state.notice("1.3.0").is_some());
        assert!(state.notice("1.4.0").is_none());
        state.skipped = Some("1.4.0".into());
        assert!(state.notice("1.3.0").is_none());
        state.skipped = None;
        state.enabled = false;
        assert!(state.notice("1.3.0").is_none());
        assert!(!state.due(5_000_000));
    }

    /// Reaches GitHub; run on demand with `--ignored`.
    #[test]
    #[ignore]
    fn live_check_reads_the_published_release() {
        let release = check().expect("live update check");
        assert!(
            crate::startup::parse_semver(&release.version).is_some(),
            "{release:?}"
        );
    }

    #[test]
    fn state_round_trips_and_tolerates_bad_files() {
        let dir = std::env::temp_dir().join(format!("sve-updates-{}", project_store::unique_id()));
        let path = dir.join("updates.json");
        assert_eq!(UpdateState::load(&path), UpdateState::default());
        let state = UpdateState {
            enabled: false,
            checked: 42,
            latest: Some(Release {
                version: "1.4.0".into(),
                url: format!("{RELEASES}tag/v1.4.0"),
            }),
            skipped: Some("1.4.0".into()),
        };
        state.save(&path).unwrap();
        assert_eq!(UpdateState::load(&path), state);
        std::fs::write(&path, b"{oops").unwrap();
        assert_eq!(UpdateState::load(&path), UpdateState::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
