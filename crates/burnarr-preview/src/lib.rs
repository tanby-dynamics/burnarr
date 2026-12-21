//! Previewing a Track: playing its audio file as it is, through the
//! system's audio output (ADR 0004).
//!
//! GPUI-free. The [`Previewer`] seam starts a [`Preview`], which pauses,
//! resumes, seeks and reports where it is. [`RodioPreviewer`] plays through
//! rodio, fed by `burnarr-audio`'s Symphonia decoding; [`FakePreviewer`],
//! always compiled, plays nothing, so tests never open an audio device.

use std::path::Path;
use std::time::Duration;

mod fake;
mod output;
mod source;

pub use fake::FakePreviewer;
pub use output::RodioPreviewer;

/// What can start previews.
pub trait Previewer: Send + Sync {
    /// Starts playing the file at `path` from its beginning. Blocks on file
    /// I/O briefly, to open the file and read its length, but never waits
    /// on the audio device: no output found shows later, as the preview's
    /// [`PreviewState::Failed`]. Stopping any other preview is the
    /// caller's business: dropping its [`Preview`].
    fn play(&self, path: &Path) -> Result<Box<dyn Preview>, PreviewError>;
}

/// One file playing. Dropping it stops it.
pub trait Preview: Send {
    /// Pauses where it is. Nothing once it has ended or failed.
    fn pause(&self);

    /// Carries on from where it paused.
    fn resume(&self);

    /// Jumps to `to` from the start, playing or paused as it was. Past the
    /// end, it ends.
    fn seek(&self, to: Duration);

    /// How far into the file it is.
    fn position(&self) -> Duration;

    /// How long the file is.
    fn length(&self) -> Duration;

    fn state(&self) -> PreviewState;
}

/// Where a preview is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewState {
    Playing,
    Paused,
    /// It played to the end of the file.
    Ended,
    Failed(PreviewError),
}

/// Why a preview couldn't start, or stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewError {
    /// There's no audio output to play through.
    NoOutput,
    /// The audio output went away while playing.
    OutputLost,
    /// The file stopped decoding partway through.
    StoppedPartway,
    /// There's no file at the path.
    Missing,
    /// The file can't be opened, or isn't audio burnarr can read.
    Unreadable,
}
