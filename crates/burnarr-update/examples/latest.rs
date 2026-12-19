//! Asks GitHub for the latest Release, as Check now does, and prints what
//! Burnarr would say: `cargo run -p burnarr-update --example latest [running]`.
//! `running` defaults to this crate's version.

use burnarr_update::{Check, GitHubReleases, Outcome, Version, check};

fn main() {
    let running = std::env::args()
        .nth(1)
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let running = Version::parse(&running).expect("a version, such as 0.2.0");
    let source = GitHubReleases::new(&running);
    match check(&source, &running, None, Check::Manual) {
        Ok(Outcome::Update(release) | Outcome::Skipped(release)) => println!(
            "Burnarr {} is available. You have {running}. ({})",
            release.version, release.url
        ),
        Ok(Outcome::UpToDate) => println!("Burnarr {running} is the latest version"),
        Err(error) => println!("Couldn't check for updates: {error}"),
    }
}
