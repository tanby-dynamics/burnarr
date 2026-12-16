//! Streaming sample-rate conversion to 44.1 kHz with rubato's `Fft`
//! resampler, a chunk at a time so long files never sit in memory whole.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use crate::convert::{CD_RATE, ConvertError};

/// Input frames per resampler chunk.
const CHUNK_FRAMES: usize = 1024;

/// Resamples interleaved `f32` audio to 44.1 kHz, trimming the resampler's
/// delay so the output lines up with the input, and ending with exactly
/// ceil(input frames × 44,100 / rate) frames, the length `layout()` counts.
pub(crate) struct Resample {
    fft: Fft<f32>,
    channels: usize,
    rate: u32,
    /// Input not yet resampled (less than one chunk between pushes).
    pending: Vec<f32>,
    /// One chunk of resampler output.
    chunk: Vec<f32>,
    /// The output a push or finish hands back.
    ready: Vec<f32>,
    /// Output frames of resampler delay still to drop.
    to_trim: usize,
    frames_in: u64,
    frames_out: u64,
}

impl Resample {
    pub(crate) fn new(rate: u32, channels: usize) -> Result<Self, ConvertError> {
        // A chunk is a whole number of blocks, the smallest input and output
        // lengths in the exact rate ratio (160 and 147 for 48 kHz).
        let common = gcd(rate as usize, CD_RATE as usize);
        let (block_in, block_out) = (rate as usize / common, CD_RATE as usize / common);
        let mut blocks = CHUNK_FRAMES.div_ceil(block_in);
        // rubato reports its delay as half the output chunk, rounded down,
        // so an odd chunk would leave half a frame of delay in the audio.
        if blocks * block_out % 2 == 1 {
            blocks += 1;
        }
        let fft = Fft::new(
            rate as usize,
            CD_RATE as usize,
            blocks * block_in,
            channels,
            FixedSync::Both,
        )
        .map_err(|_| ConvertError::Unreadable)?;
        Ok(Self {
            channels,
            rate,
            pending: Vec::new(),
            chunk: vec![0.0; fft.output_frames_max() * channels],
            ready: Vec::new(),
            to_trim: fft.output_delay(),
            frames_in: 0,
            frames_out: 0,
            fft,
        })
    }

    /// Takes more input and returns the output that's ready (often none).
    pub(crate) fn push(&mut self, input: &[f32]) -> Result<&[f32], ConvertError> {
        self.ready.clear();
        self.frames_in += (input.len() / self.channels) as u64;
        self.pending.extend_from_slice(input);
        let need = self.fft.input_frames_next();
        let mut at = 0;
        while (self.pending.len() - at) / self.channels >= need {
            self.process(at, None)?;
            at += need * self.channels;
        }
        self.pending.drain(..at);
        Ok(&self.ready)
    }

    /// Resamples what's left, then flushes the delay line, and returns the
    /// rest of the output.
    pub(crate) fn finish(&mut self) -> Result<&[f32], ConvertError> {
        self.ready.clear();
        let wanted = (u128::from(self.frames_in) * u128::from(CD_RATE))
            .div_ceil(u128::from(self.rate)) as u64;
        let left = self.pending.len() / self.channels;
        if left > 0 {
            self.process(0, Some(left))?;
        }
        self.pending.clear();
        while self.frames_out < wanted {
            self.process(0, Some(0))?;
        }
        let surplus = (self.frames_out - wanted) as usize * self.channels;
        self.ready
            .truncate(self.ready.len().saturating_sub(surplus));
        self.frames_out = wanted;
        Ok(&self.ready)
    }

    /// Resamples one chunk of `pending` from frame offset `at` (`partial`:
    /// how many real frames there are, the rest being silence).
    fn process(&mut self, at: usize, partial: Option<usize>) -> Result<(), ConvertError> {
        let ch = self.channels;
        let frames = partial.unwrap_or_else(|| self.fft.input_frames_next());
        let input = InterleavedSlice::new(&self.pending[at..at + frames * ch], ch, frames)
            .map_err(|_| ConvertError::Unreadable)?;
        let out_frames = self.chunk.len() / ch;
        let mut output = InterleavedSlice::new_mut(&mut self.chunk, ch, out_frames)
            .map_err(|_| ConvertError::Unreadable)?;
        let indexing = partial.map(|frames| Indexing::new().partial_len(frames));
        let (_, produced) = self
            .fft
            .process_into_buffer(&input, &mut output, indexing.as_ref())
            .map_err(|_| ConvertError::Unreadable)?;
        let skip = produced.min(self.to_trim);
        self.to_trim -= skip;
        self.ready
            .extend_from_slice(&self.chunk[skip * ch..produced * ch]);
        self.frames_out += (produced - skip) as u64;
        Ok(())
    }
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}
