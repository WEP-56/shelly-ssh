use semver::Version;
use serde_json::Value;

pub const RELEASES_URL: &str = "https://github.com/WEP-56/shelly-ssh/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Idle,
    Checking,
    Current { version: String },
    Available { version: String, url: String },
    Failed,
}

pub fn is_allowed_release_url(url: &str) -> bool {
    url == RELEASES_URL
}

fn status_from_json(json: &str, current_version: &Version) -> Result<Status, String> {
    let release: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    if release
        .get("draft")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || release
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Err("GitHub did not return a stable release".into());
    }
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| "GitHub release has no tag".to_owned())?;
    let version_text = tag.strip_prefix('v').unwrap_or(tag);
    let latest = Version::parse(version_text).map_err(|error| error.to_string())?;
    let version = latest.to_string();
    if latest > *current_version {
        Ok(Status::Available {
            version,
            url: RELEASES_URL.into(),
        })
    } else {
        Ok(Status::Current {
            version: current_version.to_string(),
        })
    }
}

pub fn check_latest_release() -> Status {
    let result = shelly_win32::updates::latest_release_json().and_then(|body| {
        let current = Version::parse(env!("CARGO_PKG_VERSION"))
            .map_err(|error| format!("Invalid application version: {error}"))?;
        status_from_json(&body, &current)
    });
    result.unwrap_or(Status::Failed)
}

#[cfg(test)]
mod tests {
    use super::{RELEASES_URL, Status, is_allowed_release_url, status_from_json};
    use semver::Version;

    #[test]
    fn compares_stable_release_versions_and_uses_only_the_fixed_project_page() {
        let current = Version::parse("0.2.0").unwrap();
        let available = status_from_json(
            r#"{"tag_name":"v0.3.0","draft":false,"prerelease":false,"html_url":"https://evil.example/"}"#,
            &current,
        )
        .unwrap();
        assert_eq!(
            available,
            Status::Available {
                version: "0.3.0".into(),
                url: RELEASES_URL.into(),
            }
        );
        assert!(is_allowed_release_url(RELEASES_URL));
        assert!(!is_allowed_release_url("https://evil.example/release"));
    }

    #[test]
    fn current_or_older_release_is_not_offered_and_invalid_releases_fail() {
        let current = Version::parse("0.2.0").unwrap();
        assert_eq!(
            status_from_json(r#"{"tag_name":"0.2.0"}"#, &current).unwrap(),
            Status::Current {
                version: "0.2.0".into()
            }
        );
        let newer_install = Version::parse("0.3.0").unwrap();
        assert_eq!(
            status_from_json(r#"{"tag_name":"0.2.0"}"#, &newer_install).unwrap(),
            Status::Current {
                version: "0.3.0".into()
            }
        );
        assert!(status_from_json(r#"{"tag_name":"v0.3.0","prerelease":true}"#, &current).is_err());
        assert!(status_from_json(r#"{"tag_name":"not-semver"}"#, &current).is_err());
    }
}
