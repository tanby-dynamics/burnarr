use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use burnarr_audio::ConvertError;

use burnarr_project::SAMPLES_PER_SECTOR;

use crate::cache::{Cache, MARKER_FILE, default_cache_root};
use crate::cd_text::CdText;
use crate::convert::{Stop, convert_tracks};
use crate::drive::{
    BurnContent, Cancel, CdTextOutcome, DiscState, DiscStatus, Drive, DriveError, Unsupported,
    WriteFailure,
};
use crate::failed::{Failed, Stage, TempSpace};
use crate::setup::{DiscCheck, WriteSpeed};
use crate::snapshot::BurnSnapshot;
use crate::space::CacheRoot;
use crate::{Estimate, RateMeter, RawProgress, WritePart};

/// Bytes in a sector of CD audio.
const SECTOR_BYTES: u64 = SAMPLES_PER_SECTOR * 4;

/// What a burn reports as it goes, in order: Converting each track,
/// Preparing, Writing (many), Finishing, then Done or Failed.
#[derive(Clone, Debug, PartialEq)]
pub enum BurnEvent {
    /// Decoding track `track` (1-based) of `of` into the cache. The disc
    /// isn't involved yet.
    Converting {
        track: usize,
        of: usize,
    },
    /// The drive is getting the disc ready, until its first progress.
    Preparing,
    /// The drive is writing `part`; `fraction` of the whole job is done.
    /// `estimate` is the speed it's really writing at and the time left,
    /// once a second or so of writing has been measured.
    Writing {
        part: WritePart,
        fraction: f64,
        estimate: Option<Estimate>,
    },
    /// The last sector is written; the drive is closing the disc.
    Finishing,
    Done(Done),
    Failed(Failed),
}

/// A finished burn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub tracks: usize,
    /// The drive's letter: "E:".
    pub drive: String,
    /// The burn had CD-Text to write, and the disc was written without it.
    pub cd_text_left_out: bool,
}

impl Done {
    /// "8 tracks written on drive E:."
    pub fn message(&self) -> String {
        let tracks = if self.tracks == 1 {
            "1 track".to_owned()
        } else {
            format!("{} tracks", self.tracks)
        };
        format!("{tracks} written on drive {}.", self.drive)
    }

    /// What didn't make it to the disc, if anything: the titles and
    /// artists. No note doesn't say they're there, since burnarr can't check.
    pub fn note(&self) -> Option<&'static str> {
        self.cd_text_left_out
            .then_some("The titles and artists couldn't be written to the disc")
    }
}

/// Why a burn failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Track `track` (1-based) couldn't be converted.
    Convert {
        track: usize,
        /// The track's file name: "Song.flac".
        file_name: String,
        error: ConvertError,
    },
    /// There isn't room for the converted audio where the cache goes.
    TempSpace(TempSpace),
    /// The cache couldn't be made or written.
    Cache(io::ErrorKind),
    /// Cancelled while converting.
    Cancelled,
    Write(WriteFailure),
}

impl Failure {
    /// Whether the disc survived.
    pub fn disc(&self) -> DiscState {
        match self {
            Failure::Write(failure) => failure.disc,
            _ => DiscState::Untouched,
        }
    }

    /// Whether the burn ended because it was cancelled: while converting
    /// (the disc untouched) or while writing (the disc ruined).
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self,
            Failure::Cancelled
                | Failure::Write(WriteFailure {
                    error: DriveError::Cancelled,
                    ..
                })
        )
    }
}

/// The setup choices a burn runs with. Never saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BurnOptions {
    pub speed: WriteSpeed,
    /// Opens the tray once the burn has succeeded (never after a failure).
    pub eject: bool,
    /// Writes the project's titles and artists as CD-Text, if it has any.
    /// Without, the disc is written as for a project that has none.
    pub cd_text: bool,
}

impl BurnOptions {
    /// The CD-Text a burn of `snapshot` with these options writes: the
    /// project's, if it has any and Write CD-Text is ticked.
    pub fn cd_text_of<'a>(&self, snapshot: &'a BurnSnapshot) -> Option<&'a CdText> {
        snapshot.cd_text().filter(|_| self.cd_text)
    }
}

impl Default for BurnOptions {
    /// What setup starts with: MAX, and Eject when done and Write
    /// CD-Text ticked.
    fn default() -> Self {
        Self {
            speed: WriteSpeed::Max,
            eject: true,
            cd_text: true,
        }
    }
}

/// Runs burns.
pub struct BurnJob;

impl BurnJob {
    /// Burns `snapshot` to `drive` on a thread of its own, caching the
    /// converted audio under `%TEMP%\burnarr`. `sink` hears every event, on
    /// that thread.
    pub fn start(
        drive: Arc<dyn Drive>,
        snapshot: BurnSnapshot,
        options: BurnOptions,
        sink: impl FnMut(BurnEvent) + Send + 'static,
    ) -> BurnHandle {
        Self::start_in(default_cache_root(), drive, snapshot, options, sink)
    }

    /// [`BurnJob::start`], with the cache under `cache_root`.
    pub fn start_in(
        cache_root: impl Into<CacheRoot>,
        drive: Arc<dyn Drive>,
        snapshot: BurnSnapshot,
        options: BurnOptions,
        sink: impl FnMut(BurnEvent) + Send + 'static,
    ) -> BurnHandle {
        spawn(cache_root.into(), None, drive, snapshot, options, sink)
    }
}

/// What a burn converted: its cache, and the track files once every track
/// is in it.
struct Converted {
    cache: Cache,
    files: Option<Vec<PathBuf>>,
}

type Slot = Arc<Mutex<Option<Converted>>>;

/// Starts the burn's thread. With `reuse`, a cache an earlier burn of the
/// same snapshot converted, it goes straight to Preparing.
fn spawn(
    root: CacheRoot,
    reuse: Option<Converted>,
    drive: Arc<dyn Drive>,
    snapshot: BurnSnapshot,
    options: BurnOptions,
    mut sink: impl FnMut(BurnEvent) + Send + 'static,
) -> BurnHandle {
    let cancel = Cancel::default();
    let slot: Slot = Arc::new(Mutex::new(reuse));
    let writing = Arc::new(Mutex::new(false));
    let thread = {
        let (cancel, slot, writing) = (cancel.clone(), slot.clone(), writing.clone());
        let (root, snapshot) = (root.clone(), snapshot.clone());
        std::thread::Builder::new()
            .name("burnarr burn".into())
            .spawn(move || {
                let stages = Stages {
                    cancel: &cancel,
                    writing: &writing,
                };
                let mut report = Report::default();
                let result = run(
                    &root,
                    &*drive,
                    &snapshot,
                    options,
                    stages,
                    &slot,
                    &mut report,
                    &mut sink,
                );
                if result.is_ok() && options.eject {
                    // The disc is burned whether or not the tray opens.
                    drive.eject().ok();
                }
                let letter = drive.info().letter;
                let event = match result {
                    Ok(outcome) => BurnEvent::Done(Done {
                        tracks: snapshot.tracks().len(),
                        drive: letter,
                        cd_text_left_out: options.cd_text_of(&snapshot).is_some()
                            && outcome == CdTextOutcome::LeftOut,
                    }),
                    Err(failure) => BurnEvent::Failed(Failed {
                        failure,
                        drive: letter,
                        rewritable: report.rewritable,
                        at: report.at,
                    }),
                };
                sink(event);
            })
            .expect("starting the burn thread")
    };
    BurnHandle {
        cancel,
        writing,
        ended: Arc::default(),
        thread: Some(thread),
        slot,
        root,
        snapshot,
    }
}

/// The burn's cancel flag, and whether the drive has been handed the disc:
/// once it has, a cancel ruins the disc.
#[derive(Clone, Copy)]
struct Stages<'a> {
    cancel: &'a Cancel,
    writing: &'a Mutex<bool>,
}

/// What the Failed screen needs to know about how far the write got.
#[derive(Default)]
struct Report {
    rewritable: bool,
    at: Stage,
}

/// The whole pipeline: check there's room, convert everything (unless an
/// earlier try did), then prepare the disc and write.
#[allow(clippy::too_many_arguments)]
fn run(
    root: &CacheRoot,
    drive: &dyn Drive,
    snapshot: &BurnSnapshot,
    options: BurnOptions,
    Stages { cancel, writing }: Stages,
    slot: &Mutex<Option<Converted>>,
    report: &mut Report,
    sink: &mut dyn FnMut(BurnEvent),
) -> Result<CdTextOutcome, Failure> {
    let reused = slot.lock().unwrap().as_ref().and_then(|c| c.files.clone());
    let files = match reused {
        Some(files) => files,
        None => convert(root, snapshot, cancel, slot, sink)?,
    };

    // A stop that came after the last track converted still leaves the
    // disc alone; after this, only a cancel can stop the burn.
    {
        let mut writing = writing.lock().unwrap();
        if cancel.is_set() {
            return Err(Failure::Cancelled);
        }
        *writing = true;
    }
    // Should burnarr be cut off while the drive has the disc, the next
    // launch finds this and says the disc is unusable.
    let marker = slot
        .lock()
        .unwrap()
        .as_ref()
        .map(|converted| converted.cache.dir().join(MARKER_FILE));
    if let Some(marker) = &marker {
        std::fs::write(marker, drive.info().letter).map_err(|e| Failure::Cache(e.kind()))?;
    }
    sink(BurnEvent::Preparing);
    let written = prepare_and_write(drive, snapshot, files, options, cancel, report, sink);
    // The drive has let go: whatever happened, nothing was cut off.
    if let Some(marker) = marker {
        std::fs::remove_file(marker).ok();
    }
    written
}

/// Preparing and Writing: checks the disc is still blank and the project
/// still fits (it may have changed since setup looked), then writes.
fn prepare_and_write(
    drive: &dyn Drive,
    snapshot: &BurnSnapshot,
    files: Vec<PathBuf>,
    options: BurnOptions,
    cancel: &Cancel,
    report: &mut Report,
    sink: &mut dyn FnMut(BurnEvent),
) -> Result<CdTextOutcome, Failure> {
    let layout = snapshot.layout();
    let untouched = |error| {
        Failure::Write(WriteFailure {
            disc: DiscState::Untouched,
            error,
        })
    };
    // A drive unplugged while converting (or since setup looked) reads as
    // no particular status: say what happened instead.
    if !drive.is_connected() {
        return Err(untouched(DriveError::Disconnected));
    }
    report.rewritable = match drive.status() {
        DiscStatus::Ready { rewritable } => rewritable,
        status => return Err(untouched(status_error(status))),
    };
    let check = DiscCheck::read(drive).map_err(untouched)?;
    if layout.used_sectors() > check.holds() {
        return Err(untouched(DriveError::DoesNotFit {
            holds: check.holds(),
            needs: layout.used_sectors(),
        }));
    }

    let content = BurnContent {
        layout: layout.clone(),
        track_files: files,
        cd_text: options.cd_text_of(snapshot).cloned(),
    };
    let mut finishing = false;
    let mut meter = RateMeter::default();
    let began = Instant::now();
    drive
        .write(
            &content,
            options.speed,
            &mut |progress: RawProgress| {
                if finishing {
                    return;
                }
                let part = WritePart::at(layout, progress.last_written_lba);
                let fraction = progress.fraction();
                report.at = match part {
                    WritePart::LeadIn => Stage::LeadIn,
                    _ => Stage::Percent((fraction * 100.).floor() as u32),
                };
                let estimate = meter.observe(began.elapsed(), progress);
                sink(BurnEvent::Writing {
                    part,
                    fraction,
                    estimate,
                });
                if progress.is_at_end() {
                    finishing = true;
                    report.at = Stage::Finishing;
                    sink(BurnEvent::Finishing);
                }
            },
            cancel,
        )
        .map_err(Failure::Write)
}

/// Checks there's room for the converted audio, then converts every track
/// into a new cache, which goes in `slot` either way.
fn convert(
    root: &CacheRoot,
    snapshot: &BurnSnapshot,
    cancel: &Cancel,
    slot: &Mutex<Option<Converted>>,
    sink: &mut dyn FnMut(BurnEvent),
) -> Result<Vec<PathBuf>, Failure> {
    let needs: u64 = snapshot
        .layout()
        .tracks()
        .iter()
        .map(|track| track.sectors() * SECTOR_BYTES)
        .sum();
    if let Some(free) = root.free()
        && free < needs
    {
        return Err(Failure::TempSpace(TempSpace {
            volume: root.volume(),
            needs,
            free,
        }));
    }
    let cache = Cache::create(root.path()).map_err(|e| Failure::Cache(e.kind()))?;
    let of = snapshot.tracks().len();
    let converted = convert_tracks(snapshot, &cache, cancel, |track| {
        sink(BurnEvent::Converting { track, of })
    });
    let files = converted.as_ref().ok().cloned();
    *slot.lock().unwrap() = Some(Converted {
        cache,
        files: files.clone(),
    });
    converted.map_err(|stop| match stop {
        Stop::Track(track, error) => Failure::Convert {
            track,
            file_name: snapshot.tracks()[track - 1].file_name.clone(),
            error,
        },
        Stop::Cache(kind) => Failure::Cache(kind),
        Stop::Cancelled => Failure::Cancelled,
    })
}

/// Why a disc that's no longer ready can't be burned, as the drive would
/// fail it.
fn status_error(status: DiscStatus) -> DriveError {
    match status {
        DiscStatus::Ready { .. } | DiscStatus::NotBlank => DriveError::NotBlank,
        DiscStatus::NoDisc => DriveError::NoDisc,
        DiscStatus::NotSupported(Unsupported::Drive) => DriveError::CantBurnAudio,
        DiscStatus::NotSupported(Unsupported::Disc) => DriveError::UnsupportedDisc,
        DiscStatus::NotSupported(Unsupported::UpsideDown) => DriveError::UpsideDown,
        DiscStatus::NotSupported(Unsupported::WriteProtected) => DriveError::WriteProtected,
        DiscStatus::Busy(crate::BusyReason::InUseBy(app)) => DriveError::InUseBy(app),
        DiscStatus::Busy(crate::BusyReason::Finishing) => DriveError::Busy,
    }
}

/// A running or finished burn. Keeps the burn's cache until dropped;
/// dropping it waits for the burn's thread, so for the drive.
pub struct BurnHandle {
    cancel: Cancel,
    /// Set once the drive has the disc.
    writing: Arc<Mutex<bool>>,
    /// Set when Windows ends the session: the handle then lets go without
    /// waiting for the burn.
    ended: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    slot: Slot,
    root: CacheRoot,
    snapshot: BurnSnapshot,
}

impl BurnHandle {
    /// Asks the burn to stop: at once while converting; at the drive's next
    /// progress event while writing, which ruins the disc.
    pub fn cancel(&self) {
        self.cancel.set();
    }

    /// Stops the burn if it is still converting, so the disc is never
    /// touched, and says whether it was. Once the drive has the disc this
    /// does nothing: stopping then is [`BurnHandle::cancel`], which ruins
    /// the disc.
    pub fn stop_converting(&self) -> bool {
        let writing = self.writing.lock().unwrap();
        if !*writing {
            self.cancel.set();
        }
        !*writing
    }

    /// What ends this burn when Windows ends the session; see
    /// [`SessionEnd`].
    pub fn session_end(&self) -> SessionEnd {
        SessionEnd {
            cancel: self.cancel.clone(),
            ended: self.ended.clone(),
        }
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Blocks until the burn has ended. The cache stays.
    pub fn wait(&mut self) {
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }

    /// The burn's cache folder, once converting has started.
    pub fn cache_dir(&self) -> Option<PathBuf> {
        self.slot
            .lock()
            .unwrap()
            .as_ref()
            .map(|converted| converted.cache.dir().to_owned())
    }

    /// Whether every track is in the cache, so trying again skips
    /// converting.
    pub fn is_converted(&self) -> bool {
        self.slot
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|converted| converted.files.is_some())
    }

    /// Try again: burns the same snapshot again, to `drive` (which may be
    /// another one), once this burn has ended. A cache with every track
    /// converted carries over, so it starts at Preparing; otherwise it
    /// starts over from converting.
    pub fn try_again(
        mut self,
        drive: Arc<dyn Drive>,
        options: BurnOptions,
        sink: impl FnMut(BurnEvent) + Send + 'static,
    ) -> BurnHandle {
        self.wait();
        let converted = self.slot.lock().unwrap().take();
        // A half-converted cache is no use: drop it and start over.
        let reuse = converted.filter(|c| c.files.is_some());
        spawn(
            self.root.clone(),
            reuse,
            drive,
            self.snapshot.clone(),
            options,
            sink,
        )
    }
}

/// Ends a burn because Windows is ending the session (a shutdown, restart
/// or log-off that wasn't held off): cancels it, which ruins the disc once
/// the drive has it, and makes its handle let go without waiting for the
/// drive or deleting the cache. The process is about to be killed, so the
/// interrupted-burn marker stays for the next launch to report.
/// A default one belongs to no burn.
#[derive(Clone, Debug, Default)]
pub struct SessionEnd {
    cancel: Cancel,
    ended: Arc<AtomicBool>,
}

impl SessionEnd {
    pub fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.cancel.set();
    }

    pub fn is_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

impl Drop for BurnHandle {
    fn drop(&mut self) {
        if self.ended.load(Ordering::SeqCst) {
            // Detached: the burn's thread shares the cache, which goes only
            // if the burn ends before the process does.
            self.thread.take();
            return;
        }
        self.wait();
        self.slot.lock().unwrap().take();
    }
}
