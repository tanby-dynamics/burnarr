//! Previews through the system's default audio output, with rodio.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use burnarr_audio::{FileAudio, ProbeError};
use rodio::mixer::Mixer;
use rodio::{CpalErrorKind, DeviceSinkBuilder, Player};

use crate::source::FileSource;
use crate::{Preview, PreviewError, PreviewState, Previewer};

/// Plays through the default audio output, opened at the first preview
/// and kept open, on a thread of its own, until it goes away.
#[derive(Default)]
pub struct RodioPreviewer {
    output: Mutex<Option<Output>>,
}

impl RodioPreviewer {
    pub fn new() -> Self {
        Self::default()
    }
}

/// The open audio output.
struct Output {
    mixer: Mixer,
    /// Raised when the output goes away.
    lost: Arc<AtomicBool>,
    /// Dropping it closes the output.
    _hold: mpsc::Sender<()>,
}

impl Output {
    /// Opens the default output on a thread of its own, which keeps it open
    /// until the returned `Output` is dropped. Its own thread keeps the
    /// audio backend's setup (COM on Windows) off the caller's.
    fn open() -> Result<Self, PreviewError> {
        let lost = Arc::new(AtomicBool::new(false));
        let (ready, opened) = mpsc::channel();
        let (hold, held) = mpsc::channel::<()>();
        let raise = lost.clone();
        std::thread::Builder::new()
            .name("burnarr preview output".into())
            .spawn(move || {
                let sink = DeviceSinkBuilder::from_default_device().and_then(|builder| {
                    builder
                        .with_error_callback(move |error: rodio::CpalError| {
                            if goes_away(error.kind()) {
                                raise.store(true, Ordering::SeqCst);
                            }
                        })
                        .open_stream()
                });
                match sink {
                    Ok(mut sink) => {
                        sink.log_on_drop(false);
                        if ready.send(Ok(sink.mixer().clone())).is_ok() {
                            // Returns once the `Output` is dropped.
                            let _ = held.recv();
                        }
                    }
                    Err(_) => {
                        let _ = ready.send(Err(PreviewError::NoOutput));
                    }
                }
            })
            .map_err(|_| PreviewError::NoOutput)?;
        let mixer = opened.recv().unwrap_or(Err(PreviewError::NoOutput))?;
        Ok(Self {
            mixer,
            lost,
            _hold: hold,
        })
    }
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

        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        // An output that went away is opened again: the default may be
        // another device by now.
        if output
            .as_ref()
            .is_some_and(|output| output.lost.load(Ordering::SeqCst))
        {
            *output = None;
        }
        if output.is_none() {
            *output = Some(Output::open()?);
        }
        let output = output.as_ref().expect("just opened");
        let player = Player::connect_new(&output.mixer);
        player.append(source);
        Ok(Box::new(RodioPreview {
            player,
            length,
            failed,
            lost: output.lost.clone(),
        }))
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
}

impl Preview for RodioPreview {
    fn pause(&self) {
        self.player.pause();
    }

    fn resume(&self) {
        self.player.play();
    }

    fn seek(&self, to: Duration) {
        // A seek waits for the output to take it, which a lost output
        // never does.
        if !self.lost.load(Ordering::SeqCst) {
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
        if self.lost.load(Ordering::SeqCst) {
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
