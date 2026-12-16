use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use burnarr_audio::ConvertError;

use crate::cache::{Cache, MARKER_FILE, default_cache_root};
use crate::convert::{Stop, convert_tracks};
use crate::drive::{Cancel, DiscState, Drive, DriveError, WriteFailure};
use crate::setup::WriteSpeed;
use crate::snapshot::BurnSnapshot;
use crate::{RawProgress, WritePart};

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
    Writing {
        part: WritePart,
        fraction: f64,
    },
    /// The last sector is written; the drive is closing the disc.
    Finishing,
    Done(Done),
    Failed(Failure),
}

/// A finished burn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub tracks: usize,
    /// The drive's letter: "E:".
    pub drive: String,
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
}

/// Why a burn failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Track `track` (1-based) couldn't be converted.
    Convert {
        track: usize,
        error: ConvertError,
    },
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
}

impl Default for BurnOptions {
    /// What setup starts with: MAX, and Eject when done ticked.
    fn default() -> Self {
        Self {
            speed: WriteSpeed::Max,
            eject: true,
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
        Self::start_in(&default_cache_root(), drive, snapshot, options, sink)
    }

    /// [`BurnJob::start`], with the cache under `cache_root`.
    pub fn start_in(
        cache_root: &Path,
        drive: Arc<dyn Drive>,
        snapshot: BurnSnapshot,
        options: BurnOptions,
        mut sink: impl FnMut(BurnEvent) + Send + 'static,
    ) -> BurnHandle {
        let cancel = Cancel::default();
        let cache = Arc::new(Mutex::new(None));
        let writing = Arc::new(Mutex::new(false));
        let thread = {
            let (cancel, cache, root) = (cancel.clone(), cache.clone(), cache_root.to_owned());
            let writing = writing.clone();
            std::thread::Builder::new()
                .name("burnarr burn".into())
                .spawn(move || {
                    let stages = Stages {
                        cancel: &cancel,
                        writing: &writing,
                    };
                    let result = run(
                        &root,
                        &*drive,
                        &snapshot,
                        options.speed,
                        stages,
                        &cache,
                        &mut sink,
                    );
                    if result.is_ok() && options.eject {
                        // The disc is burned whether or not the tray opens.
                        drive.eject().ok();
                    }
                    let event = match result {
                        Ok(()) => BurnEvent::Done(Done {
                            tracks: snapshot.tracks().len(),
                            drive: drive.info().letter,
                        }),
                        Err(failure) => BurnEvent::Failed(failure),
                    };
                    sink(event);
                })
                .expect("starting the burn thread")
        };
        BurnHandle {
            cancel,
            writing,
            thread: Some(thread),
            cache,
        }
    }
}

/// The burn's cancel flag, and whether the drive has been handed the disc:
/// once it has, a cancel ruins the disc.
#[derive(Clone, Copy)]
struct Stages<'a> {
    cancel: &'a Cancel,
    writing: &'a Mutex<bool>,
}

/// The whole pipeline: convert everything, then write.
fn run(
    root: &Path,
    drive: &dyn Drive,
    snapshot: &BurnSnapshot,
    speed: WriteSpeed,
    Stages { cancel, writing }: Stages,
    slot: &Mutex<Option<Cache>>,
    sink: &mut dyn FnMut(BurnEvent),
) -> Result<(), Failure> {
    let cache = Cache::create(root).map_err(|e| Failure::Cache(e.kind()))?;
    let of = snapshot.tracks().len();
    let converted = convert_tracks(snapshot, &cache, cancel, |track| {
        sink(BurnEvent::Converting { track, of })
    });
    *slot.lock().unwrap() = Some(cache);
    let files = converted.map_err(|stop| match stop {
        Stop::Track(track, error) => Failure::Convert { track, error },
        Stop::Cache(kind) => Failure::Cache(kind),
        Stop::Cancelled => Failure::Cancelled,
    })?;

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
        .map(|cache| cache.dir().join(MARKER_FILE));
    if let Some(marker) = &marker {
        std::fs::write(marker, drive.info().letter).map_err(|e| Failure::Cache(e.kind()))?;
    }
    sink(BurnEvent::Preparing);
    let layout = snapshot.layout();
    let mut finishing = false;
    let written = drive
        .write(
            layout,
            &files,
            speed,
            &mut |progress: RawProgress| {
                if finishing {
                    return;
                }
                sink(BurnEvent::Writing {
                    part: WritePart::at(layout, progress.last_written_lba),
                    fraction: progress.fraction(),
                });
                if progress.is_at_end() {
                    finishing = true;
                    sink(BurnEvent::Finishing);
                }
            },
            cancel,
        )
        .map_err(Failure::Write);
    // The drive has let go: whatever happened, nothing was cut off.
    if let Some(marker) = marker {
        std::fs::remove_file(marker).ok();
    }
    written
}

/// A running or finished burn. Keeps the burn's cache until dropped;
/// dropping it waits for the burn's thread, so for the drive.
pub struct BurnHandle {
    cancel: Cancel,
    /// Set once the drive has the disc.
    writing: Arc<Mutex<bool>>,
    thread: Option<JoinHandle<()>>,
    cache: Arc<Mutex<Option<Cache>>>,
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
        self.cache
            .lock()
            .unwrap()
            .as_ref()
            .map(|cache| cache.dir().to_owned())
    }
}

impl Drop for BurnHandle {
    fn drop(&mut self) {
        self.wait();
        self.cache.lock().unwrap().take();
    }
}
