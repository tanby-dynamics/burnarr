//! Decoding a source file as it is, for previewing: its own sample rate,
//! as floating point, mono or stereo. Surround is mixed down to stereo.
//! Nothing is resampled or dithered.

use std::path::Path;

use symphonia::core::audio::Channels;
use symphonia::core::codecs::audio::AudioDecoder;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo};
use symphonia::core::units::{TimeBase, Timestamp};

use crate::{Opened, ProbeError, open_decoder};

/// How much of each source channel goes to the left and the right.
type Gains = Vec<(f32, f32)>;

/// A source file being decoded as it is, a block at a time.
pub struct FileAudio {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    rate: u32,
    /// The source's own channels.
    source_channels: usize,
    /// For more than two channels: how each one is mixed into stereo.
    mixdown: Option<Gains>,
    /// The decoded packet, interleaved, in the source's channels.
    decoded: Vec<f32>,
    /// The block `next_block` hands out, in [`Self::channels`].
    block: Vec<f32>,
    /// After a seek: the first frame to hand out, in the track's timestamps.
    skip_to: Option<i64>,
}

impl FileAudio {
    /// Opens a source for decoding. Blocks on file I/O.
    pub fn open(path: &Path) -> Result<Self, ProbeError> {
        let Opened {
            format,
            decoder,
            track_id,
            time_base,
            rate,
            channels,
            ..
        } = open_decoder(path)?;
        let source_channels = channels.count();
        let mixdown = (source_channels > 2).then(|| mixdown_gains(&channels));
        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            rate,
            source_channels,
            mixdown,
            decoded: Vec::new(),
            block: Vec::new(),
            skip_to: None,
        })
    }

    /// The source's own sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// 1 for mono, else 2: surround comes out as stereo.
    pub fn channels(&self) -> u16 {
        if self.source_channels == 1 { 1 } else { 2 }
    }

    /// The next block of interleaved samples in [`Self::channels`], or
    /// `None` at the end of the source. A packet that won't decode fails the
    /// source as `Unreadable`.
    pub fn next_block(&mut self) -> Result<Option<&[f32]>, ProbeError> {
        loop {
            let Some(packet) = self
                .format
                .next_packet()
                .map_err(|_| ProbeError::Unreadable)?
            else {
                return Ok(None);
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = self
                .decoder
                .decode(&packet)
                .map_err(|_| ProbeError::Unreadable)?;
            self.decoded.resize(decoded.samples_interleaved(), 0.0);
            decoded.copy_to_slice_interleaved(&mut self.decoded[..]);
            // The decoder trims a packet's start before handing it out.
            let first = packet
                .pts
                .get()
                .saturating_add(packet.trim_start.get() as i64);
            let skip = match self.skip_to {
                Some(to) => self.frames_between(first, to),
                None => 0,
            };
            let frames = self.decoded.len() / self.source_channels;
            if skip >= frames {
                continue;
            }
            self.skip_to = None;
            let from = &self.decoded[skip * self.source_channels..];
            self.block.clear();
            match &self.mixdown {
                None => self.block.extend_from_slice(from),
                Some(gains) => {
                    for frame in from.chunks_exact(self.source_channels) {
                        let (left, right) = frame
                            .iter()
                            .zip(gains)
                            .fold((0.0, 0.0), |(l, r), (s, (gl, gr))| (l + s * gl, r + s * gr));
                        self.block.extend_from_slice(&[left, right]);
                    }
                }
            }
            return Ok(Some(&self.block));
        }
    }

    /// Carries on from `frame` (counted at the source's rate from its
    /// start). Past the end, the source ends.
    pub fn seek(&mut self, frame: u64) -> Result<(), ProbeError> {
        let ts = self.timestamp(frame);
        let seeked = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Timestamp {
                ts: Timestamp::new(ts),
                track_id: self.track_id,
            },
        );
        self.decoder.reset();
        match seeked {
            Ok(_) => {
                self.skip_to = Some(ts);
                Ok(())
            }
            // Symphonia refuses a seek past the end: read on to the end
            // and hand nothing out.
            Err(symphonia::core::errors::Error::SeekError(_)) => {
                self.skip_to = Some(i64::MAX);
                Ok(())
            }
            Err(_) => Err(ProbeError::Unreadable),
        }
    }

    /// `frame` in the track's timestamps.
    fn timestamp(&self, frame: u64) -> i64 {
        let ts = match self.time_base {
            Some(base) => {
                u128::from(frame) * u128::from(base.denom.get())
                    / (u128::from(base.numer.get()) * u128::from(self.rate))
            }
            None => u128::from(frame),
        };
        i64::try_from(ts).unwrap_or(i64::MAX)
    }

    /// How many frames lie from timestamp `from` up to timestamp `to`.
    fn frames_between(&self, from: i64, to: i64) -> usize {
        let ticks = u128::try_from(to.saturating_sub(from)).unwrap_or(0);
        let frames = match self.time_base {
            Some(base) => {
                ticks * u128::from(base.numer.get()) * u128::from(self.rate)
                    / u128::from(base.denom.get())
            }
            None => ticks,
        };
        usize::try_from(frames).unwrap_or(usize::MAX)
    }
}

/// How to mix `channels` (more than two) into stereo, as a stereo player
/// downmixes: the front left and right as they are, centre channels into
/// both at −3 dB, other left and right channels into their side at −3 dB,
/// and no LFE. Scaled down so a full-scale signal on every channel at once
/// can't clip.
fn mixdown_gains(channels: &Channels) -> Gains {
    const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let gains: Gains = match channels {
        Channels::Positioned(positions) => positions
            .iter_names()
            .map(|(name, _)| match name {
                "FRONT_LEFT" => (1.0, 0.0),
                "FRONT_RIGHT" => (0.0, 1.0),
                _ if name.contains("LFE") => (0.0, 0.0),
                _ if name.contains("LEFT") => (HALF_POWER, 0.0),
                _ if name.contains("RIGHT") => (0.0, HALF_POWER),
                _ => (HALF_POWER, HALF_POWER),
            })
            .collect(),
        // Unnamed channels: the first two as left and right, the rest into
        // both.
        other => (0..other.count())
            .map(|ix| match ix {
                0 => (1.0, 0.0),
                1 => (0.0, 1.0),
                _ => (HALF_POWER, HALF_POWER),
            })
            .collect(),
    };
    let (left, right) = gains
        .iter()
        .fold((0.0f32, 0.0f32), |(l, r), (gl, gr)| (l + gl, r + gr));
    let scale = left.max(right).max(1.0);
    gains
        .into_iter()
        .map(|(l, r)| (l / scale, r / scale))
        .collect()
}
