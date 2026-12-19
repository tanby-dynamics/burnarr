//! Burning a project to a disc: the drive seam, a scriptable fake drive, and
//! the burn job that converts every track into a cache, then writes it.
//!
//! GPUI-free. The job runs on its own thread and reports through a sink
//! closure; see `docs/adr/0002-burn-disc-at-once-through-imapi2.md` for why it
//! burns the way it does.

use std::sync::Arc;

mod cache;
pub mod cd_text;
mod convert;
mod desktop;
mod drive;
mod failed;
mod fake;
#[cfg(windows)]
pub mod imapi;
mod job;
mod progress;
mod setup;
mod snapshot;
mod space;

pub use cache::{Cache, LOCK_FILE, MARKER_FILE, Sweep, default_cache_root, sweep_stale_cache};
pub use cd_text::{CdText, CdTextError};
pub use desktop::{Activity, Desktop, Effects, SHUTDOWN_REASON, Taskbar};
pub use drive::{
    BurnContent, BusyReason, Cancel, CdTextOutcome, DiscState, DiscStatus, Drive, DriveError,
    DriveInfo, DriveList, NoDrives, Unsupported, WriteFailure,
};
pub use failed::{Failed, Stage, TempSpace};
pub use fake::{FakeDrive, FakeDrives, Written};
pub use job::{BurnEvent, BurnHandle, BurnJob, BurnOptions, Done, Failure, SessionEnd};
pub use progress::{Estimate, RateMeter, RawProgress, WritePart};
pub use setup::{
    Badge, CD_TEXT_NOTE, Chosen, DiscCheck, Footer, SpeedOption, WriteSpeed, speed_options,
};
pub use snapshot::{BurnSnapshot, SnapshotTrack};
pub use space::CacheRoot;

/// The drives the app burns to. Debug builds run with
/// `BURNARR_FAKE_DRIVE=1` get one fake drive, E:, that takes about half a
/// minute to "write" a disc. Otherwise it's the real drives: through IMAPI2
/// on Windows, none elsewhere yet.
pub fn drives() -> Arc<dyn DriveList> {
    let fake =
        cfg!(debug_assertions) && std::env::var_os("BURNARR_FAKE_DRIVE").is_some_and(|v| v == "1");
    if fake {
        Arc::new(FakeDrives(vec![
            FakeDrive::new("E:", "Fake Writer")
                .with_step(600)
                .with_delay(std::time::Duration::from_millis(40)),
        ]))
    } else {
        real_drives()
    }
}

#[cfg(windows)]
fn real_drives() -> Arc<dyn DriveList> {
    Arc::new(imapi::ImapiDrives)
}

#[cfg(not(windows))]
fn real_drives() -> Arc<dyn DriveList> {
    Arc::new(NoDrives)
}
