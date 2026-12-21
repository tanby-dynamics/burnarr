//! Previews through the system's default audio output, with rodio.

use std::any::Any;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use burnarr_audio::{FileAudio, ProbeError};
use rodio::mixer::Mixer;
use rodio::queue::SourcesQueueOutput;
use rodio::{CpalErrorKind, DeviceSinkBuilder, Player};

use crate::source::FileSource;
use crate::{Preview, PreviewError, PreviewState, Previewer};

/// Opens an output, on the output's own thread: its mixer, and whatever
/// keeps it open until dropped. Raises the flag it's given when the output
/// goes away. `None` when there's no output.
type Open = dyn Fn(Arc<AtomicBool>) -> Option<(Mixer, Box<dyn Any>)> + Send + Sync;

/// Plays through the default audio output, opened at the first preview
/// and kept open, on a thread of its own, until it goes away.
///
/// Starting a preview never waits on the audio device: the output opens on
/// its own thread and takes the preview when it's ready. A preview started
/// where there's no output fails with [`PreviewError::NoOutput`] once that
/// thread finds out.
pub struct RodioPreviewer {
    open: Arc<Open>,
    output: Mutex<Option<Output>>,
}

impl Default for RodioPreviewer {
    fn default() -> Self {
        Self::new()
    }
}

impl RodioPreviewer {
    pub fn new() -> Self {
        Self::opening_with(Arc::new(open_default))
    }

    fn opening_with(open: Arc<Open>) -> Self {
        Self {
            open,
            output: Mutex::new(None),
        }
    }

    /// Starts `source` on the output, opening it first if there's none or
    /// the last one went away. Never waits for the output to open.
    fn start(&self, source: FileSource, length: Duration, failed: Arc<AtomicBool>) -> RodioPreview {
        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        // An output that went away, or was never found, is opened again:
        // the default may be another device by now.
        if output.as_ref().is_some_and(Output::gone) {
            *output = None;
        }
        if output.is_none() {
            *output = Output::open(self.open.clone());
        }
        let (player, queue) = Player::new();
        player.append(source);
        let link = Arc::new(AtomicU8::new(WAITING));
        let lost = match output.as_ref() {
            Some(output) => {
                output.attach(queue, link.clone());
                output.lost.clone()
            }
            None => {
                link.store(NO_OUTPUT, Ordering::SeqCst);
                Arc::new(AtomicBool::new(false))
            }
        };
        RodioPreview {
            player,
            length,
            failed,
            lost,
            link,
        }
    }
}

/// Where a preview's player stands with the output.
const WAITING: u8 = 0;
const ATTACHED: u8 = 1;
const NO_OUTPUT: u8 = 2;

/// A player's queue for the output thread to play, and where to say it did.
struct Attach {
    queue: SourcesQueueOutput,
    link: Arc<AtomicU8>,
}

/// The output's thread: opening, open, or found there's none.
struct Output {
    /// Hands players to the thread. Dropping it closes the output.
    attach: mpsc::Sender<Attach>,
    /// Raised when the output goes away.
    lost: Arc<AtomicBool>,
    /// Raised when there was no output to open.
    refused: Arc<AtomicBool>,
}

impl Output {
    /// Starts opening an output on a thread of its own, which keeps it open
    /// until the returned `Output` is dropped. Its own thread keeps the
    /// audio backend's setup (COM on Windows) off the caller's, and the
    /// caller never waits for it. `None` if the thread can't start.
    fn open(open: Arc<Open>) -> Option<Self> {
        let lost = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(AtomicBool::new(false));
        let (attach, players) = mpsc::channel::<Attach>();
        let (raise, refuse) = (lost.clone(), refused.clone());
        std::thread::Builder::new()
            .name("burnarr preview output".into())
            .spawn(move || match open(raise) {
                Some((mixer, _keep_open)) => {
                    // Returns once the `Output` is dropped.
                    for player in players {
                        mixer.add(player.queue);
                        player.link.store(ATTACHED, Ordering::SeqCst);
                    }
                }
                None => {
                    refuse.store(true, Ordering::SeqCst);
                    for player in players {
                        player.link.store(NO_OUTPUT, Ordering::SeqCst);
                    }
                }
            })
            .ok()?;
        Some(Self {
            attach,
            lost,
            refused,
        })
    }

    fn gone(&self) -> bool {
        self.lost.load(Ordering::SeqCst) || self.refused.load(Ordering::SeqCst)
    }

    fn attach(&self, queue: SourcesQueueOutput, link: Arc<AtomicU8>) {
        if let Err(mpsc::SendError(player)) = self.attach.send(Attach { queue, link }) {
            player.link.store(NO_OUTPUT, Ordering::SeqCst);
        }
    }
}

/// Opens the system's default output.
fn open_default(lost: Arc<AtomicBool>) -> Option<(Mixer, Box<dyn Any>)> {
    let mut sink = DeviceSinkBuilder::from_default_device()
        .and_then(|builder| {
            builder
                .with_error_callback(move |error: rodio::CpalError| {
                    if goes_away(error.kind()) {
                        lost.store(true, Ordering::SeqCst);
                    }
                })
                .open_stream()
        })
        .ok()?;
    sink.log_on_drop(false);
    let mixer = sink.mixer().clone();
    Some((mixer, Box::new(sink)))
}

/// Whether a stream error means the output has gone. A route change (the
/// default output switching to another device) and glitches don't.
fn goes_away(kind: CpalErrorKind) -> bool {
    matches!(
        kind,
        CpalErrorKind::DeviceNotAvailable
            | CpalErrorKind::StreamInvalidated
            | CpalErrorKind::HostUnavailable
            | CpalErrorKind::BackendError
            | CpalErrorKind::Other
    )
}

impl Previewer for RodioPreviewer {
    fn play(&self, path: &Path) -> Result<Box<dyn Preview>, PreviewError> {
        let probe = burnarr_audio::probe(path).map_err(from_probe)?;
        let audio = FileAudio::open(path).map_err(from_probe)?;
        let length = Duration::from_secs_f64(probe.frames as f64 / f64::from(probe.sample_rate));
        let failed = Arc::new(AtomicBool::new(false));
        let source =
            FileSource::new(audio, length, failed.clone()).ok_or(PreviewError::Unreadable)?;
        Ok(Box::new(self.start(source, length, failed)))
    }
}

fn from_probe(error: ProbeError) -> PreviewError {
    match error {
        ProbeError::Missing => PreviewError::Missing,
        ProbeError::Unreadable => PreviewError::Unreadable,
    }
}

/// A file playing through rodio. Dropping the player stops it.
struct RodioPreview {
    player: Player,
    length: Duration,
    failed: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
    /// Whether the output has taken the player yet.
    link: Arc<AtomicU8>,
}

impl Preview for RodioPreview {
    fn pause(&self) {
        self.player.pause();
    }

    fn resume(&self) {
        self.player.play();
    }

    fn seek(&self, to: Duration) {
        // A seek waits for the output to take it, which an output that's
        // still opening, was never found or was lost doesn't do. Seeking
        // before the output opens does nothing.
        if self.link.load(Ordering::SeqCst) == ATTACHED && !self.lost.load(Ordering::SeqCst) {
            let _ = self.player.try_seek(to.min(self.length));
        }
    }

    fn position(&self) -> Duration {
        self.player.get_pos().min(self.length)
    }

    fn length(&self) -> Duration {
        self.length
    }

    fn state(&self) -> PreviewState {
        if self.link.load(Ordering::SeqCst) == NO_OUTPUT {
            PreviewState::Failed(PreviewError::NoOutput)
        } else if self.lost.load(Ordering::SeqCst) {
            PreviewState::Failed(PreviewError::OutputLost)
        } else if self.failed.load(Ordering::SeqCst) {
            PreviewState::Failed(PreviewError::StoppedPartway)
        } else if self.player.empty() {
            PreviewState::Ended
        } else if self.player.is_paused() {
            PreviewState::Paused
        } else {
            PreviewState::Playing
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;
    use std::path::PathBuf;
    use std::time::Instant;

    use super::*;

    fn fixture() -> PathBuf {
        // 0.5 s at 44.1 kHz, stereo.
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../burnarr-audio/tests/fixtures/wav-info-title.wav")
    }

    /// An output that opens when the test says, as a mixer nothing pulls.
    fn held_open() -> (RodioPreviewer, mpsc::Sender<bool>) {
        let (say, heard) = mpsc::channel::<bool>();
        let heard = Mutex::new(heard);
        let open = move |_lost: Arc<AtomicBool>| {
            let found = heard.lock().unwrap().recv().unwrap_or(false);
            found.then(|| {
                let (mixer, source) =
                    rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(44_100).unwrap());
                (mixer, Box::new(source) as Box<dyn Any>)
            })
        };
        (RodioPreviewer::opening_with(Arc::new(open)), say)
    }

    /// Waits up to a second for `preview` to leave `state`.
    fn settle(preview: &dyn Preview, state: PreviewState) -> PreviewState {
        let start = Instant::now();
        while preview.state() == state && start.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        preview.state()
    }

    #[test]
    fn play_starts_without_waiting_for_the_output_to_open() {
        let (previewer, say) = held_open();
        let preview = previewer.play(&fixture()).unwrap();
        assert_eq!(preview.state(), PreviewState::Playing);
        // The output is still opening: seeking now neither waits nor fails.
        preview.seek(Duration::from_millis(100));
        say.send(true).unwrap();
        // Attached to the output, it carries on.
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(preview.state(), PreviewState::Playing);
    }

    #[test]
    fn with_no_output_the_preview_fails_once_the_thread_finds_out() {
        let (previewer, say) = held_open();
        let preview = previewer.play(&fixture()).unwrap();
        say.send(false).unwrap();
        assert_eq!(
            settle(preview.as_ref(), PreviewState::Playing),
            PreviewState::Failed(PreviewError::NoOutput)
        );

        // The next preview tries again, and finds one this time.
        let next = previewer.play(&fixture()).unwrap();
        say.send(true).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(next.state(), PreviewState::Playing);
    }

    #[test]
    fn seeking_while_paused_returns_promptly_and_stays_paused() {
        let path = fixture();
        let probe = burnarr_audio::probe(&path).unwrap();
        let length = Duration::from_secs_f64(probe.frames as f64 / f64::from(probe.sample_rate));
        let failed = Arc::new(AtomicBool::new(false));
        let source =
            FileSource::new(FileAudio::open(&path).unwrap(), length, failed.clone()).unwrap();
        let (player, mut queue) = Player::new();
        player.append(source);
        let preview = RodioPreview {
            player,
            length,
            failed,
            lost: Arc::new(AtomicBool::new(false)),
            link: Arc::new(AtomicU8::new(ATTACHED)),
        };
        preview.pause();
        // Stands in for the device, pulling samples as an output does.
        let running = Arc::new(AtomicBool::new(true));
        let pulling = running.clone();
        let device = std::thread::spawn(move || {
            while pulling.load(Ordering::SeqCst) {
                for _ in 0..441 {
                    queue.next();
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });

        let start = Instant::now();
        preview.seek(Duration::from_millis(250));
        let took = start.elapsed();
        std::thread::sleep(Duration::from_millis(30));
        running.store(false, Ordering::SeqCst);
        device.join().unwrap();

        assert!(took < Duration::from_millis(200), "took {took:?}");
        assert_eq!(preview.state(), PreviewState::Paused);
        assert_eq!(preview.position(), Duration::from_millis(250));
    }
}
