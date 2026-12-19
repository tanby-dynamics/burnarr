//! The drive seam: what the burn job and the Burn dialog need from a drive
//! that can burn CDs. `FakeDrive` implements it for tests and for
//! `BURNARR_FAKE_DRIVE=1`; IMAPI2 implements it on Windows.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use burnarr_project::DiscLayout;

use crate::RawProgress;
use crate::cd_text::CdText;
use crate::setup::WriteSpeed;

/// Which drive, and how the user knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveInfo {
    /// Stable for as long as the drive is connected.
    pub id: String,
    /// Its drive letter with the colon: "E:".
    pub letter: String,
    /// The drive's model: "USB Slim Writer".
    pub name: String,
}

/// What's in a drive, as far as burning goes. Each case carries what the
/// Burn dialog's badge and footer need to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscStatus {
    /// A blank disc burnarr can burn.
    Ready {
        rewritable: bool,
    },
    /// The tray is empty.
    NoDisc,
    /// A disc with something on it (a burned audio CD reads as CD-ROM).
    NotBlank,
    NotSupported(Unsupported),
    Busy(BusyReason),
}

/// Why a drive or its disc can't be burned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// The drive can't burn audio disc-at-once.
    Drive,
    /// A DVD, BD or other disc that isn't a CD-R or CD-RW.
    Disc,
    UpsideDown,
    WriteProtected,
}

/// Why a drive can't be used right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusyReason {
    /// Another app holds the drive; its name if Windows knows it.
    InUseBy(Option<String>),
    /// The drive is still finishing an earlier job.
    Finishing,
}

/// Whether a failed burn wrote anything to the disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscState {
    /// Nothing was written: the disc can still be burned.
    Untouched,
    /// Writing had started: the disc can't be used.
    Ruined,
}

/// What went wrong at the drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriveError {
    NoDisc,
    NotBlank,
    UpsideDown,
    WriteProtected,
    /// The drive can't burn audio disc-at-once.
    CantBurnAudio,
    /// A DVD, BD or other disc that isn't a CD-R or CD-RW.
    UnsupportedDisc,
    /// The disc holds fewer sectors than the project needs.
    DoesNotFit {
        holds: u64,
        needs: u64,
    },
    InUseBy(Option<String>),
    Busy,
    Disconnected,
    /// The drive ran out of audio to write (buffer underrun).
    Underrun,
    WriteError,
    Cancelled,
    /// An error burnarr doesn't recognise, as its HRESULT.
    Unknown(u32),
}

/// What a burn puts on the disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnContent {
    pub layout: DiscLayout,
    /// One cached file per track, in layout order, each exactly the track's
    /// sectors.
    pub track_files: Vec<PathBuf>,
    /// For the lead-in. `None` when there are no titles or artists to
    /// write, or they aren't wanted.
    pub cd_text: Option<CdText>,
}

/// What became of the CD-Text in a write that finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CdTextOutcome {
    /// The drive was given it. Whether it's on the disc, burnarr can't
    /// check.
    Sent,
    /// The disc was written without: there was none, the drive can't write
    /// it, or something went wrong with it before the write began.
    LeftOut,
}

/// Why a write failed, and whether the disc survived it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteFailure {
    pub disc: DiscState,
    pub error: DriveError,
}

/// Asks a running write to stop. The drive checks it at each progress
/// event; a write that has started leaves the disc ruined.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// A drive that can burn CDs.
pub trait Drive: Send + Sync {
    fn info(&self) -> DriveInfo;

    /// Whether the drive is still there: false once it has been unplugged
    /// (or otherwise vanished) since it was listed.
    fn is_connected(&self) -> bool;

    /// What's in the drive now. Cheap enough to poll every couple of
    /// seconds.
    fn status(&self) -> DiscStatus;

    /// How many sectors the disc holds: prepares the disc, reads its last
    /// possible lead-out start, and releases it.
    fn free_sectors(&self) -> Result<u64, DriveError>;

    /// The speeds the drive can write the disc in it at, in sectors a
    /// second (75 is 1×). Empty when it doesn't say.
    fn write_speeds(&self) -> Vec<u32>;

    /// Whether the drive can write CD-Text: not when it takes only P and Q
    /// subcode. `None` when it doesn't say. Never asked while polling: it
    /// may be slow, and the answer doesn't change with the disc.
    fn takes_cd_text(&self) -> Option<bool>;

    /// Writes `content` disc-at-once, at `speed`. CD-Text never stops a
    /// burn: when it can't be written, the disc is burned without and the
    /// outcome says so. Blocks until the drive is done; `on_progress` hears
    /// each raw progress event.
    fn write(
        &self,
        content: &BurnContent,
        speed: WriteSpeed,
        on_progress: &mut dyn FnMut(RawProgress),
        cancel: &Cancel,
    ) -> Result<CdTextOutcome, WriteFailure>;

    /// Opens the tray.
    fn eject(&self) -> Result<(), DriveError>;
}

/// The drives that can burn CDs.
pub trait DriveList: Send + Sync {
    fn drives(&self) -> Vec<Arc<dyn Drive>>;
}

/// No drives at all.
pub struct NoDrives;

impl DriveList for NoDrives {
    fn drives(&self) -> Vec<Arc<dyn Drive>> {
        Vec::new()
    }
}
