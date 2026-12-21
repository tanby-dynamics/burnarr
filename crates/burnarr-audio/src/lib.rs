//! Reading audio files for burnarr: which files count as audio, and what a
//! file holds (title, artist, exact length, channels).
//!
//! GPUI-free. Lengths come from Symphonia, tags from lofty, which also reads the
//! `id3 ` chunk Symphonia skips in WAV files.

use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::prelude::*;
use lofty::tag::Tag;
use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, Track, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

mod convert;
mod dither;
mod file_audio;
mod gather;
mod resample;

pub use convert::{CdAudio, ConvertError};
pub use file_audio::FileAudio;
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
    /// The tag artist, if the file has a non-blank one.
    pub artist: Option<String>,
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

/// Reads a file's title, artist, exact length and channel count, without
/// decoding it (MP3s without a Xing/Info/VBRI header have their frames counted).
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

    let tags = read_tags(path);
    Ok(Probe {
        title: tags.title,
        artist: tags.artist,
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

/// A source file opened for decoding its default audio track.
pub(crate) struct Opened {
    pub format: Box<dyn FormatReader>,
    pub decoder: Box<dyn symphonia::core::codecs::audio::AudioDecoder>,
    pub track_id: u32,
    pub time_base: Option<symphonia::core::units::TimeBase>,
    pub rate: u32,
    pub channels: symphonia::core::audio::Channels,
    pub bits_per_sample: Option<u32>,
}

/// Opens a file and a decoder for its default audio track, decoding as many
/// frames as `probe` counts.
pub(crate) fn open_decoder(path: &Path) -> Result<Opened, ProbeError> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;

    let format = open_format(path)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(ProbeError::Unreadable)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(ProbeError::Unreadable)?;
    let rate = params.sample_rate.ok_or(ProbeError::Unreadable)?;
    let channels = params.channels.clone().ok_or(ProbeError::Unreadable)?;
    if channels.count() == 0 {
        return Err(ProbeError::Unreadable);
    }
    // Without a LAME tag, Symphonia trims an MP3 to a length estimated
    // from its first frames (Symphonia#638). `probe` counts every frame,
    // so decode them all, untrimmed, to match.
    let headerless_mp3 = params.codec == CODEC_ID_MP3 && track.delay.is_none();
    let options = AudioDecoderOptions::default().gapless(!headerless_mp3);
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &options)
        .map_err(|_| ProbeError::Unreadable)?;
    Ok(Opened {
        track_id: track.id,
        time_base: track.time_base,
        rate,
        channels,
        bits_per_sample: params.bits_per_sample,
        decoder,
        format,
    })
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

/// What a file's tags say, without blank values.
#[derive(Default)]
struct Tags {
    title: Option<String>,
    artist: Option<String>,
}

/// The file's tag title and tag artist, each from the first tag that has a
/// non-blank one. A file whose tags can't be read has neither.
fn read_tags(path: &Path) -> Tags {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false);
    let Ok(file) = lofty::probe::Probe::open(path).and_then(|probe| probe.options(options).read())
    else {
        return Tags::default();
    };
    let first = |value: fn(&Tag) -> Option<Cow<'_, str>>| {
        file.primary_tag()
            .into_iter()
            .chain(file.tags())
            .find_map(|tag| {
                value(tag)
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty())
            })
    };
    Tags {
        title: first(|tag| tag.title()),
        artist: first(|tag| tag.artist()),
    }
}
