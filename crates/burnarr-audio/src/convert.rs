//! Decoding a source file to CD audio: 44.1 kHz, 16-bit, stereo.
//!
//! 16-bit 44.1 kHz sources pass through bit-exact. Everything else is
//! decoded to floating point, resampled to 44.1 kHz with rubato's `Fft` if
//! its rate differs, and TPDF-dithered to 16-bit. Mono becomes L = R. The
//! output is always exactly ceil(frames × 44,100 / rate) frames, the length
//! `probe` reports and `layout()` places.

use std::path::Path;

use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::{FormatReader, TrackType};

use crate::dither::Dither;
use crate::resample::Resample;
use crate::{ProbeError, open_format};

/// The CD's sample rate.
pub(crate) const CD_RATE: u32 = 44_100;

/// Why a source couldn't be decoded to CD audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertError {
    /// There is no file at the path.
    Missing,
    /// The file can't be opened, is damaged, or isn't audio burnarr reads.
    Unreadable,
    /// The source has more than two channels (5.1 and the like).
    TooManyChannels,
}

impl From<ProbeError> for ConvertError {
    fn from(error: ProbeError) -> Self {
        match error {
            ProbeError::Missing => ConvertError::Missing,
            ProbeError::Unreadable => ConvertError::Unreadable,
        }
    }
}

/// How decoded samples become CD samples.
enum Route {
    /// 16-bit 44.1 kHz: copied as they are.
    Exact { samples: Vec<i16> },
    /// Anything else: floating point, resampled if need be, then dithered.
    Dithered {
        samples: Vec<f32>,
        resample: Option<Box<Resample>>,
        dither: Dither,
    },
}

/// A source file being decoded to CD audio, a block at a time.
pub struct CdAudio {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    /// The source's channels: 1 or 2.
    channels: usize,
    route: Route,
    /// The block `next_block` hands out, always stereo.
    block: Vec<i16>,
    finished: bool,
}

impl CdAudio {
    /// Opens a source for decoding. Blocks on file I/O: call it off the UI
    /// thread.
    pub fn open(path: &Path) -> Result<Self, ConvertError> {
        let format = open_format(path)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(ConvertError::Unreadable)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or(ConvertError::Unreadable)?;
        let rate = params.sample_rate.ok_or(ConvertError::Unreadable)?;
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count())
            .ok_or(ConvertError::Unreadable)?;
        match channels {
            1 | 2 => {}
            0 => return Err(ConvertError::Unreadable),
            _ => return Err(ConvertError::TooManyChannels),
        }
        // Without a LAME tag, Symphonia trims an MP3 to a length estimated
        // from its first frames (Symphonia#638). `probe` counts every frame,
        // so decode them all, untrimmed, to match.
        let headerless_mp3 = params.codec == CODEC_ID_MP3 && track.delay.is_none();
        let options = AudioDecoderOptions::default().gapless(!headerless_mp3);
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &options)
            .map_err(|_| ConvertError::Unreadable)?;
        let route = if rate == CD_RATE && params.bits_per_sample == Some(16) {
            Route::Exact {
                samples: Vec::new(),
            }
        } else {
            Route::Dithered {
                samples: Vec::new(),
                resample: if rate == CD_RATE {
                    None
                } else {
                    Some(Box::new(Resample::new(rate, channels)?))
                },
                dither: Dither::new(),
            }
        };
        let track_id = track.id;
        Ok(Self {
            format,
            decoder,
            track_id,
            channels,
            route,
            block: Vec::new(),
            finished: false,
        })
    }

    /// The next block of interleaved stereo samples (left, right, left, …),
    /// or `None` at the end of the source.
    pub fn next_block(&mut self) -> Result<Option<&[i16]>, ConvertError> {
        loop {
            if self.finished {
                return Ok(None);
            }
            self.block.clear();
            match self
                .format
                .next_packet()
                .map_err(|_| ConvertError::Unreadable)?
            {
                None => {
                    self.finished = true;
                    self.flush()?;
                }
                Some(packet) if packet.track_id == self.track_id => {
                    // A damaged packet would leave a hole in the audio, a
                    // glitch on the disc, so any decode error fails the source.
                    let decoded = self
                        .decoder
                        .decode(&packet)
                        .map_err(|_| ConvertError::Unreadable)?;
                    match &mut self.route {
                        Route::Exact { samples } => {
                            samples.resize(decoded.samples_interleaved(), 0);
                            decoded.copy_to_slice_interleaved(&mut samples[..]);
                            push_stereo(&mut self.block, self.channels, samples.iter().copied());
                        }
                        Route::Dithered {
                            samples,
                            resample,
                            dither,
                        } => {
                            samples.resize(decoded.samples_interleaved(), 0.0);
                            decoded.copy_to_slice_interleaved(&mut samples[..]);
                            let ready = match resample {
                                Some(resample) => resample.push(samples)?,
                                None => &samples[..],
                            };
                            let quantised = ready.iter().map(|&s| dither.quantise(s));
                            push_stereo(&mut self.block, self.channels, quantised);
                        }
                    }
                }
                Some(_) => {}
            }
            if !self.block.is_empty() {
                return Ok(Some(&self.block));
            }
        }
    }

    /// At the end of the source, puts the resampler's remaining output in
    /// `block`.
    fn flush(&mut self) -> Result<(), ConvertError> {
        if let Route::Dithered {
            resample: Some(resample),
            dither,
            ..
        } = &mut self.route
        {
            let tail = resample.finish()?;
            let quantised = tail.iter().map(|&s| dither.quantise(s));
            push_stereo(&mut self.block, self.channels, quantised);
        }
        Ok(())
    }
}

/// Appends interleaved samples of `channels` channels as stereo: mono
/// becomes L = R.
fn push_stereo(block: &mut Vec<i16>, channels: usize, samples: impl Iterator<Item = i16>) {
    if channels == 1 {
        for sample in samples {
            block.extend_from_slice(&[sample, sample]);
        }
    } else {
        block.extend(samples);
    }
}
