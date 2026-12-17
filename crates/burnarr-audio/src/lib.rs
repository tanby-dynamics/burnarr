//! Reading audio files for burnarr: which files count as audio, and what a
//! file holds (title, exact length, channels).
//!
//! GPUI-free. Lengths come from Symphonia, titles from lofty, which also reads
//! the `id3 ` chunk Symphonia skips in WAV files.

use std::fs::File;
use std::io;
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::prelude::*;
use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, Track, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

mod convert;
mod dither;
mod gather;
mod resample;

pub use convert::{CdAudio, ConvertError};
pub use gather::{Gathered, gather};

/// The file extensions burnarr reads, lowercase and without the dot.
pub const EXTENSIONS: [&str; 6] = ["wav", "flac", "mp3", "ogg", "aif", "aiff"];

/// Whether a file is audio burnarr reads, judged by its extension.
pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// What probing an audio file found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    /// The tag title, if the file has a non-blank one.
    pub title: Option<String>,
    /// The exact number of frames (samples per channel) a decode yields.
    pub frames: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Why a file couldn't be probed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeError {
    /// There is no file at the path.
    Missing,
    /// The file can't be opened, or isn't audio burnarr can read.
    Unreadable,
}

/// Reads a file's title, exact length and channel count, without decoding
/// it (MP3s without a Xing/Info/VBRI header have their frames counted).
/// Blocks on file I/O: call it off the UI thread.
pub fn probe(path: &Path) -> Result<Probe, ProbeError> {
    let mut format = open_format(path)?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or(ProbeError::Unreadable)?
        .clone();
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(ProbeError::Unreadable)?;
    let sample_rate = params.sample_rate.ok_or(ProbeError::Unreadable)?;
    let channels = params
        .channels
        .as_ref()
        .and_then(|channels| u16::try_from(channels.count()).ok())
        .ok_or(ProbeError::Unreadable)?;

    // Without a LAME tag, an MP3's `num_frames` is either a Xing/VBRI count or
    // an estimate from its first frames (Symphonia#638). Count instead.
    let headerless_mp3 = params.codec == CODEC_ID_MP3 && track.delay.is_none();
    let frames = match track.num_frames {
        Some(frames) if !headerless_mp3 => frames,
        _ => count_frames(format.as_mut(), &track)?,
    };

    Ok(Probe {
        title: read_title(path),
        frames,
        sample_rate,
        channels,
    })
}

/// Opens a file and finds its container format.
fn open_format(path: &Path) -> Result<Box<dyn FormatReader>, ProbeError> {
    let file = File::open(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ProbeError::Missing,
        _ => ProbeError::Unreadable,
    })?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| ProbeError::Unreadable)
}

/// Counts a track's frames by reading every packet, without decoding.
///
/// Only for tracks with no encoder delay to trim. Each packet is counted at
/// the first packet's size: in Symphonia 0.6.1 a packet past a wrong
/// length estimate reports end-trim on top of its full `dur`, so `block_dur`
/// overcounts. Every packet in an MPEG audio stream is the same size.
fn count_frames(format: &mut dyn FormatReader, track: &Track) -> Result<u64, ProbeError> {
    let mut packets = 0u64;
    let mut frames_per_packet = 0u64;
    while let Some(packet) = format.next_packet().map_err(|_| ProbeError::Unreadable)? {
        if packet.track_id != track.id {
            continue;
        }
        if packets == 0 {
            frames_per_packet = packet.block_dur().get();
        }
        packets += 1;
    }
    Ok(packets * frames_per_packet)
}

/// The file's tag title, if any tag has a non-blank one.
fn read_title(path: &Path) -> Option<String> {
    let file = lofty::probe::Probe::open(path)
        .ok()?
        .options(
            ParseOptions::new()
                .read_properties(false)
                .read_cover_art(false),
        )
        .read()
        .ok()?;
    file.primary_tag()
        .into_iter()
        .chain(file.tags())
        .find_map(|tag| {
            tag.title()
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty())
        })
}
