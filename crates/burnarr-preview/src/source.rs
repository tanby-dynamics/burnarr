//! A file decoded by `burnarr-audio`, as a rodio [`Source`].

use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use burnarr_audio::{FileAudio, ProbeError};
use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};

/// What [`FileSource`] reads: a [`FileAudio`], or a scripted stand-in in
/// tests.
pub(crate) trait Blocks: Send {
    fn channels(&self) -> u16;
    fn sample_rate(&self) -> u32;
    fn next_block(&mut self) -> Result<Option<&[f32]>, ProbeError>;
    fn seek(&mut self, frame: u64) -> Result<(), ProbeError>;
}

impl Blocks for FileAudio {
    fn channels(&self) -> u16 {
        FileAudio::channels(self)
    }

    fn sample_rate(&self) -> u32 {
        FileAudio::sample_rate(self)
    }

    fn next_block(&mut self) -> Result<Option<&[f32]>, ProbeError> {
        FileAudio::next_block(self)
    }

    fn seek(&mut self, frame: u64) -> Result<(), ProbeError> {
        FileAudio::seek(self, frame)
    }
}

/// Samples from a file, a block at a time. When the file stops decoding,
/// the source ends early and raises `failed`.
pub(crate) struct FileSource<A = FileAudio> {
    audio: A,
    channels: ChannelCount,
    rate: SampleRate,
    length: Duration,
    block: Vec<f32>,
    at: usize,
    ended: bool,
    failed: Arc<AtomicBool>,
}

/// The file decoded partway and then failed.
#[derive(Debug)]
struct Damaged;

impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the file stopped decoding")
    }
}

impl std::error::Error for Damaged {}

impl<A: Blocks> FileSource<A> {
    /// `length` is the file's, as `burnarr_audio::probe` measures it.
    pub fn new(audio: A, length: Duration, failed: Arc<AtomicBool>) -> Option<Self> {
        Some(Self {
            channels: NonZero::new(audio.channels())?,
            rate: NonZero::new(audio.sample_rate())?,
            audio,
            length,
            block: Vec::new(),
            at: 0,
            ended: false,
            failed,
        })
    }

    fn fail(&mut self) {
        self.ended = true;
        self.failed.store(true, Ordering::SeqCst);
    }
}

impl<A: Blocks> Iterator for FileSource<A> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        while self.at == self.block.len() {
            if self.ended {
                return None;
            }
            match self.audio.next_block() {
                Ok(Some(block)) => {
                    self.block.clear();
                    self.block.extend_from_slice(block);
                    self.at = 0;
                }
                Ok(None) => self.ended = true,
                Err(_) => self.fail(),
            }
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl<A: Blocks> Source for FileSource<A> {
    fn current_span_len(&self) -> Option<usize> {
        // The rate and channels never change.
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(self.length)
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let frame = (pos.as_secs_f64() * f64::from(self.rate.get())) as u64;
        self.block.clear();
        self.at = 0;
        match self.audio.seek(frame) {
            Ok(()) => {
                self.ended = false;
                Ok(())
            }
            Err(_) => {
                self.fail();
                Err(SeekError::Other(Arc::new(Damaged)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../burnarr-audio/tests/fixtures")
            .join(name)
    }

    fn source(path: &Path) -> (FileSource, Arc<AtomicBool>) {
        let failed = Arc::new(AtomicBool::new(false));
        let audio = FileAudio::open(path).unwrap();
        let source = FileSource::new(audio, Duration::from_millis(500), failed.clone()).unwrap();
        (source, failed)
    }

    #[test]
    fn it_plays_the_whole_file_at_its_own_rate_and_channels() {
        // 0.5 s at 44.1 kHz, stereo.
        let (source, failed) = source(&fixture("wav-info-title.wav"));
        assert_eq!(source.sample_rate().get(), 44_100);
        assert_eq!(source.channels().get(), 2);
        assert_eq!(source.total_duration(), Some(Duration::from_millis(500)));
        assert_eq!(source.count(), 22_050 * 2);
        assert!(!failed.load(Ordering::SeqCst));
    }

    #[test]
    fn seeking_skips_to_that_time() {
        let (mut source, _) = source(&fixture("wav-info-title.wav"));
        source.next();
        source.try_seek(Duration::from_millis(250)).unwrap();
        assert_eq!(source.count(), 11_025 * 2);
    }

    /// Two blocks of audio, then a packet that won't decode.
    struct DamagedHalfway {
        blocks: Vec<Vec<f32>>,
        block: Vec<f32>,
    }

    impl Blocks for DamagedHalfway {
        fn channels(&self) -> u16 {
            2
        }

        fn sample_rate(&self) -> u32 {
            44_100
        }

        fn next_block(&mut self) -> Result<Option<&[f32]>, ProbeError> {
            if self.blocks.is_empty() {
                return Err(ProbeError::Unreadable);
            }
            self.block = self.blocks.remove(0);
            Ok(Some(&self.block))
        }

        fn seek(&mut self, _: u64) -> Result<(), ProbeError> {
            Ok(())
        }
    }

    #[test]
    fn a_file_that_stops_decoding_ends_early_and_says_so() {
        let failed = Arc::new(AtomicBool::new(false));
        let audio = DamagedHalfway {
            blocks: vec![vec![0.5; 8], vec![0.25; 8]],
            block: Vec::new(),
        };
        let source = FileSource::new(audio, Duration::from_secs(1), failed.clone()).unwrap();
        assert_eq!(source.count(), 16, "it plays what decoded");
        assert!(failed.load(Ordering::SeqCst));
    }
}
