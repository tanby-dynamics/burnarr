//! A previewer that plays nothing, for tests: time only moves when the test
//! says so, and it records what it was asked to play.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{Preview, PreviewError, PreviewState, Previewer};

/// The length every fake preview reports unless told otherwise.
const LENGTH: Duration = Duration::from_secs(180);

#[derive(Debug)]
struct Played {
    path: PathBuf,
    position: Duration,
    paused: bool,
    /// `Ended` or `Failed` once it has stopped by itself.
    stopped: Option<PreviewState>,
    /// False once its [`Preview`] is dropped.
    held: bool,
}

impl Played {
    fn state(&self) -> PreviewState {
        match self.stopped {
            Some(state) => state,
            None if self.paused => PreviewState::Paused,
            None => PreviewState::Playing,
        }
    }

    /// Still making sound, or able to again.
    fn is_live(&self) -> bool {
        self.held && self.stopped.is_none()
    }
}

#[derive(Debug)]
struct Script {
    length: Duration,
    refuse: Option<PreviewError>,
    played: Vec<Played>,
}

/// A scriptable [`Previewer`]. Clones share the script and the record, so a
/// test keeps one to look at and drive afterwards.
#[derive(Clone, Debug)]
pub struct FakePreviewer {
    script: Arc<Mutex<Script>>,
}

impl Default for FakePreviewer {
    fn default() -> Self {
        Self::new()
    }
}

impl FakePreviewer {
    /// Plays any file, each three minutes long.
    pub fn new() -> Self {
        Self {
            script: Arc::new(Mutex::new(Script {
                length: LENGTH,
                refuse: None,
                played: Vec::new(),
            })),
        }
    }

    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Each preview from now on is `length` long.
    pub fn with_length(self, length: Duration) -> Self {
        self.script().length = length;
        self
    }

    /// Every `play` from now on fails with `error`, as with no audio output.
    pub fn refusing(self, error: PreviewError) -> Self {
        self.script().refuse = Some(error);
        self
    }

    /// Lets `play` work again.
    pub fn accept(&self) {
        self.script().refuse = None;
    }

    /// Every file it was asked to play, in order, including refused ones.
    pub fn asked(&self) -> Vec<PathBuf> {
        self.script()
            .played
            .iter()
            .map(|p| p.path.clone())
            .collect()
    }

    /// The files making sound now.
    pub fn sounding(&self) -> Vec<PathBuf> {
        self.with_live(|p| !p.paused)
    }

    /// The files paused now, still able to resume.
    pub fn paused(&self) -> Vec<PathBuf> {
        self.with_live(|p| p.paused)
    }

    fn with_live(&self, keep: impl Fn(&Played) -> bool) -> Vec<PathBuf> {
        self.script()
            .played
            .iter()
            .filter(|p| p.is_live() && keep(p))
            .map(|p| p.path.clone())
            .collect()
    }

    /// The position of the newest preview still held.
    pub fn position(&self) -> Option<Duration> {
        self.script()
            .played
            .iter()
            .rev()
            .find(|p| p.held)
            .map(|p| p.position)
    }

    /// Time passes: every preview making sound moves on by `by`, and one
    /// that reaches its end ends.
    pub fn advance(&self, by: Duration) {
        let mut script = self.script();
        let length = script.length;
        for played in script
            .played
            .iter_mut()
            .filter(|p| p.is_live() && !p.paused)
        {
            played.position = (played.position + by).min(length);
            if played.position == length {
                played.stopped = Some(PreviewState::Ended);
            }
        }
    }

    /// Every live preview stops with `error`, as when the output goes away
    /// or the file stops decoding.
    pub fn fail(&self, error: PreviewError) {
        for played in self.script().played.iter_mut().filter(|p| p.is_live()) {
            played.stopped = Some(PreviewState::Failed(error));
        }
    }
}

impl Previewer for FakePreviewer {
    fn play(&self, path: &Path) -> Result<Box<dyn Preview>, PreviewError> {
        let mut script = self.script();
        let refused = script.refuse;
        script.played.push(Played {
            path: path.to_owned(),
            position: Duration::ZERO,
            paused: false,
            stopped: None,
            held: refused.is_none(),
        });
        if let Some(error) = refused {
            return Err(error);
        }
        Ok(Box::new(FakePreview {
            script: self.script.clone(),
            ix: script.played.len() - 1,
        }))
    }
}

/// One fake preview: a place in the script's record.
struct FakePreview {
    script: Arc<Mutex<Script>>,
    ix: usize,
}

impl FakePreview {
    fn with<R>(&self, f: impl FnOnce(&mut Played, Duration) -> R) -> R {
        let mut script = self.script.lock().unwrap_or_else(|e| e.into_inner());
        let length = script.length;
        f(&mut script.played[self.ix], length)
    }
}

impl Preview for FakePreview {
    fn pause(&self) {
        self.with(|p, _| p.paused = p.stopped.is_none());
    }

    fn resume(&self) {
        self.with(|p, _| p.paused = false);
    }

    fn seek(&self, to: Duration) {
        self.with(|p, length| {
            if p.stopped.is_none() {
                p.position = to.min(length);
                if p.position == length {
                    p.stopped = Some(PreviewState::Ended);
                }
            }
        });
    }

    fn position(&self) -> Duration {
        self.with(|p, _| p.position)
    }

    fn length(&self) -> Duration {
        self.with(|_, length| length)
    }

    fn state(&self) -> PreviewState {
        self.with(|p, _| p.state())
    }
}

impl Drop for FakePreview {
    fn drop(&mut self) {
        self.with(|p, _| p.held = false);
    }
}
