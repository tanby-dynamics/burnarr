//! Decoding a source file to CD audio: 44.1 kHz, 16-bit, stereo.
//!
//! For now only sources already in that format are converted, and they pass
//! through bit-exact. Resampling, dithering and mono come with #32.

use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::{FormatReader, TrackType};

use crate::{ProbeError, open_format};

/// The CD's sample rate.
const CD_RATE: u32 = 44_100;

/// Why a source couldn't be decoded to CD audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertError {
    /// There is no file at the path.
    Missing,
    /// The file can't be opened, is damaged, or isn't audio burnarr reads.
    Unreadable,
    /// The source isn't 44.1 kHz 16-bit stereo, which this build can't
    /// convert yet.
    NotCdFormat,
}

impl From<ProbeError> for ConvertError {
    fn from(error: ProbeError) -> Self {
        match error {
            ProbeError::Missing => ConvertError::Missing,
            ProbeError::Unreadable => ConvertError::Unreadable,
        }
    }
}

/// A source file being decoded to CD audio, a block at a time.
pub struct CdAudio {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    block: Vec<i16>,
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
        let stereo = params.channels.as_ref().map(|c| c.count()) == Some(2);
        if params.sample_rate != Some(CD_RATE) || params.bits_per_sample != Some(16) || !stereo {
            return Err(ConvertError::NotCdFormat);
        }
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| ConvertError::Unreadable)?;
        let track_id = track.id;
        Ok(Self {
            format,
            decoder,
            track_id,
            block: Vec::new(),
        })
    }

    /// The next block of interleaved stereo samples (left, right, left, …),
    /// or `None` at the end of the source.
    pub fn next_block(&mut self) -> Result<Option<&[i16]>, ConvertError> {
        loop {
            let Some(packet) = self
                .format
                .next_packet()
                .map_err(|_| ConvertError::Unreadable)?
            else {
                return Ok(None);
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // A damaged packet would leave a hole in the audio, a glitch on
            // the disc, so any decode error fails the source.
            let decoded = self
                .decoder
                .decode(&packet)
                .map_err(|_| ConvertError::Unreadable)?;
            if decoded.frames() == 0 {
                continue;
            }
            self.block.resize(decoded.samples_interleaved(), 0);
            decoded.copy_to_slice_interleaved(&mut self.block);
            return Ok(Some(&self.block));
        }
    }
}
