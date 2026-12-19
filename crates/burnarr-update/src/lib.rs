//! Whether an Update exists: a Release newer than the running Burnarr.
//! Burnarr only tells the user about one; it never downloads or installs
//! anything (`docs/adr/0003-inno-setup-installer-and-update-notices.md`).

mod decision;
mod source;

pub use decision::{Check, is_update};
pub use semver::Version;
pub use source::{
    CheckError, FakeReleaseSource, GitHubReleases, Release, ReleaseSource, read_response,
};

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// An Update to tell the user about.
    Update(Release),
    /// At startup only: an Update the user chose not to be asked about, the
    /// Skipped version or one older than it.
    Skipped(Release),
    /// The running version is the latest, or there is no Release yet.
    UpToDate,
}

/// Asks `source` for the latest Release and decides whether it's an Update
/// to show. Blocks, so call it off the UI thread.
pub fn check(
    source: &dyn ReleaseSource,
    running: &Version,
    skipped: Option<&Version>,
    kind: Check,
) -> Result<Outcome, CheckError> {
    Ok(match source.latest()? {
        Some(latest) if is_update(running, &latest.version, skipped, kind) => {
            Outcome::Update(latest)
        }
        Some(latest) if latest.version > *running => Outcome::Skipped(latest),
        _ => Outcome::UpToDate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> Version {
        Version::new(0, 2, 0)
    }

    #[test]
    fn a_newer_release_is_an_update_with_its_page() {
        let outcome = check(
            &FakeReleaseSource::release("0.3.0"),
            &running(),
            None,
            Check::Startup,
        );
        let Ok(Outcome::Update(release)) = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(release.version, Version::new(0, 3, 0));
        assert_eq!(
            release.url,
            "https://github.com/tanby-dynamics/burnarr/releases/tag/v0.3.0"
        );
    }

    #[test]
    fn the_skipped_version_is_skipped_at_startup_only() {
        let source = FakeReleaseSource::release("0.3.0");
        let skipped = Version::new(0, 3, 0);
        let at = |kind| check(&source, &running(), Some(&skipped), kind);
        let Ok(Outcome::Skipped(release)) = at(Check::Startup) else {
            panic!("{:?}", at(Check::Startup));
        };
        assert_eq!(release.version, skipped);
        assert!(matches!(at(Check::Manual), Ok(Outcome::Update(_))));
    }

    #[test]
    fn no_release_yet_is_up_to_date() {
        let outcome = check(&FakeReleaseSource::none(), &running(), None, Check::Manual);
        assert_eq!(outcome, Ok(Outcome::UpToDate));
    }

    #[test]
    fn a_failure_is_passed_on() {
        let outcome = check(
            &FakeReleaseSource::failing("offline"),
            &running(),
            None,
            Check::Manual,
        );
        assert_eq!(outcome, Err(CheckError::new("offline")));
    }
}
