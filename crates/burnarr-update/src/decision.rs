//! The pure decision: is there an Update to tell the user about?

use semver::Version;

/// Why Burnarr is checking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The quiet check when Burnarr starts: it says nothing about the
    /// Skipped version, or anything older.
    Startup,
    /// Check now in Settings: it reports any Update, skipped or not.
    Manual,
}

/// Whether `latest`, the newest Release, is an Update worth showing to
/// someone running `running`. `skipped` is the Skipped version as Settings
/// hold it; one that isn't a version is ignored.
pub fn is_update(running: &Version, latest: &Version, skipped: Option<&str>, check: Check) -> bool {
    if latest <= running {
        return false;
    }
    let skipped = skipped.and_then(|text| Version::parse(text).ok());
    match (check, skipped) {
        (Check::Startup, Some(skipped)) => latest > &skipped,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn startup(running: &str, latest: &str, skipped: Option<&str>) -> bool {
        is_update(&v(running), &v(latest), skipped, Check::Startup)
    }

    fn manual(running: &str, latest: &str, skipped: Option<&str>) -> bool {
        is_update(&v(running), &v(latest), skipped, Check::Manual)
    }

    #[test]
    fn a_newer_release_is_an_update() {
        assert!(startup("0.2.0", "0.3.0", None));
        assert!(manual("0.2.0", "0.3.0", None));
        assert!(startup("0.2.0", "0.2.1", None));
        assert!(startup("0.9.0", "0.10.0", None), "numbers, not text");
    }

    #[test]
    fn the_running_release_is_not_an_update() {
        assert!(!startup("0.2.0", "0.2.0", None));
        assert!(!manual("0.2.0", "0.2.0", None));
    }

    #[test]
    fn an_older_release_is_not_an_update() {
        assert!(!startup("0.3.0", "0.2.0", None));
        assert!(!manual("0.3.0", "0.2.0", None));
    }

    #[test]
    fn the_release_of_a_running_pre_release_is_an_update() {
        assert!(startup("0.3.0-beta.1", "0.3.0", None));
        assert!(!startup("0.3.0-beta.1", "0.2.9", None));
    }

    #[test]
    fn startup_stays_quiet_about_the_skipped_version() {
        assert!(!startup("0.2.0", "0.3.0", Some("0.3.0")));
    }

    #[test]
    fn startup_reports_a_release_newer_than_the_skipped_version() {
        assert!(startup("0.2.0", "0.4.0", Some("0.3.0")));
    }

    #[test]
    fn startup_stays_quiet_when_the_skipped_version_is_newer_than_the_latest() {
        assert!(!startup("0.2.0", "0.3.0", Some("0.4.0")));
    }

    #[test]
    fn a_manual_check_ignores_the_skipped_version() {
        assert!(manual("0.2.0", "0.3.0", Some("0.3.0")));
        assert!(manual("0.2.0", "0.3.0", Some("0.4.0")));
        assert!(!manual("0.3.0", "0.3.0", Some("0.2.0")));
    }

    #[test]
    fn a_skipped_version_that_isnt_a_version_is_ignored() {
        assert!(startup("0.2.0", "0.3.0", Some("soon")));
        assert!(startup("0.2.0", "0.3.0", Some("")));
    }
}
