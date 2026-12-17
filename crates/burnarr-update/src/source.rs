//! Where the latest Release comes from: GitHub's Releases API, or a fake.

use std::fmt;
use std::time::Duration;

use semver::Version;
use serde_json::Value;

/// A published version of Burnarr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The Release's page, where its installer is downloaded.
    pub url: String,
}

/// Why the latest Release couldn't be found.
///
/// [`message`](Self::message) is for the user: whole sentences saying what
/// happened and what to do next, shown under "Couldn't check for updates",
/// with no codes or library text. `Display` adds the raw detail (an HTTP
/// status, a network error) for stderr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckError {
    message: String,
    detail: Option<String>,
}

impl CheckError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: None,
        }
    }

    /// Keeps `detail`, the raw cause, for stderr only.
    pub fn with_detail(mut self, detail: impl fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    /// What to show the user.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(detail) = &self.detail {
            write!(f, " ({detail})")?;
        }
        Ok(())
    }
}

impl std::error::Error for CheckError {}

/// Finds the latest stable Release. Blocks, so call it off the UI thread.
pub trait ReleaseSource: Send + Sync {
    /// The latest Release, or `None` when there is none yet.
    fn latest(&self) -> Result<Option<Release>, CheckError>;
}

/// The endpoint every installed copy polls. It leaves out drafts and
/// pre-releases. See ADR 0003 before changing it.
const LATEST_URL: &str = "https://api.github.com/repos/tanby-dynamics/burnarr/releases/latest";

/// The real [`ReleaseSource`]: GitHub's Releases API, over the platform's
/// own TLS.
pub struct GitHubReleases {
    agent: ureq::Agent,
    user_agent: String,
}

impl GitHubReleases {
    /// Asks as `burnarr/<running>`, as GitHub wants a User-Agent.
    pub fn new(running: &Version) -> Self {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(15)))
            // Error statuses come back as responses, for `read_response`.
            .http_status_as_error(false)
            .build();
        Self {
            agent: config.into(),
            user_agent: format!("burnarr/{running}"),
        }
    }
}

impl ReleaseSource for GitHubReleases {
    fn latest(&self) -> Result<Option<Release>, CheckError> {
        let mut response = self
            .agent
            .get(LATEST_URL)
            .header("User-Agent", &self.user_agent)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| {
                CheckError::new(
                    "Burnarr couldn't reach GitHub. \
                     Check your internet connection, then try again.",
                )
                .with_detail(e)
            })?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().map_err(|e| {
            CheckError::new("GitHub's answer was cut off. Try again later.").with_detail(e)
        })?;
        read_response(status, &body)
    }
}

/// Reads GitHub's answer to `releases/latest`. A 404 means no Release has
/// been published yet.
pub fn read_response(status: u16, body: &str) -> Result<Option<Release>, CheckError> {
    match status {
        200 => parse_release(body).map(Some),
        404 => Ok(None),
        403 | 429 => Err(CheckError::new(
            "GitHub is limiting how often it can be asked. Try again in an hour.",
        )
        .with_detail(format_args!("HTTP status {status}"))),
        status => Err(
            CheckError::new("GitHub couldn't answer just now. Try again later.")
                .with_detail(format_args!("HTTP status {status}")),
        ),
    }
}

fn parse_release(body: &str) -> Result<Release, CheckError> {
    let not_understood = |why: &str| {
        CheckError::new("GitHub's answer wasn't understood. Try again later.").with_detail(why)
    };
    let json: Value = serde_json::from_str(body).map_err(|e| not_understood(&e.to_string()))?;
    let tag = json["tag_name"]
        .as_str()
        .ok_or_else(|| not_understood("no tag_name"))?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| not_understood(&format!("{tag} isn't a version")))?;
    let url = json["html_url"]
        .as_str()
        .ok_or_else(|| not_understood("no html_url"))?
        .to_owned();
    Ok(Release { version, url })
}

/// A [`ReleaseSource`] that answers without the network: for tests, and
/// for debug builds run with `BURNARR_FAKE_UPDATE=<version>`.
#[derive(Clone, Debug)]
pub struct FakeReleaseSource(Result<Option<Release>, CheckError>);

impl FakeReleaseSource {
    /// The latest Release is `version`, with the page its tag would have.
    pub fn release(version: &str) -> Self {
        let version = Version::parse(version).expect("a version");
        let url = format!("https://github.com/tanby-dynamics/burnarr/releases/tag/v{version}");
        Self(Ok(Some(Release { version, url })))
    }

    /// No Release has been published.
    pub fn none() -> Self {
        Self(Ok(None))
    }

    /// The check fails, with `message`.
    pub fn failing(message: &str) -> Self {
        Self(Err(CheckError::new(message)))
    }
}

impl ReleaseSource for FakeReleaseSource {
    fn latest(&self) -> Result<Option<Release>, CheckError> {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from a real `releases/latest` answer.
    const LATEST: &str = r#"{
        "url": "https://api.github.com/repos/tanby-dynamics/burnarr/releases/1",
        "html_url": "https://github.com/tanby-dynamics/burnarr/releases/tag/v0.3.0",
        "id": 1,
        "tag_name": "v0.3.0",
        "target_commitish": "main",
        "name": "Burnarr 0.3.0",
        "draft": false,
        "prerelease": false,
        "assets": []
    }"#;

    #[test]
    fn a_release_is_read_from_its_tag_and_page() {
        assert_eq!(
            read_response(200, LATEST),
            Ok(Some(Release {
                version: Version::new(0, 3, 0),
                url: "https://github.com/tanby-dynamics/burnarr/releases/tag/v0.3.0".into(),
            }))
        );
    }

    #[test]
    fn a_tag_without_a_v_is_read_too() {
        let body = LATEST.replace("\"v0.3.0\"", "\"0.3.0\"");
        let release = read_response(200, &body).unwrap().unwrap();
        assert_eq!(release.version, Version::new(0, 3, 0));
    }

    #[test]
    fn not_found_means_no_release_yet() {
        let body = r#"{"message":"Not Found","documentation_url":"https://docs.github.com/rest/releases/releases#get-the-latest-release","status":"404"}"#;
        assert_eq!(read_response(404, body), Ok(None));
    }

    #[test]
    fn a_rate_limit_is_an_error() {
        let error = read_response(403, r#"{"message":"API rate limit exceeded"}"#).unwrap_err();
        assert_eq!(
            error.message(),
            "GitHub is limiting how often it can be asked. Try again in an hour."
        );
    }

    #[test]
    fn other_statuses_are_errors_whose_code_is_kept_off_the_message() {
        let error = read_response(502, "").unwrap_err();
        assert_eq!(
            error.message(),
            "GitHub couldn't answer just now. Try again later."
        );
        assert!(error.to_string().contains("502"), "for stderr: {error}");
    }

    #[test]
    fn a_bad_answer_is_an_error() {
        for body in [
            "<html>",
            "{}",
            r#"{"tag_name":"latest","html_url":"x"}"#,
            r#"{"tag_name":"v1.0.0"}"#,
        ] {
            let error = read_response(200, body).unwrap_err();
            assert_eq!(
                error.message(),
                "GitHub's answer wasn't understood. Try again later.",
                "{body}"
            );
            assert!(error.to_string().len() > error.message().len(), "{error}");
        }
    }
}
