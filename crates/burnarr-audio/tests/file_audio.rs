//! `FileAudio` against the fixtures: a source decoded as it is, for
//! previewing.

use std::path::PathBuf;

use burnarr_audio::{FileAudio, ProbeError};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Every interleaved sample left in `audio`.
fn rest(audio: &mut FileAudio) -> Vec<f32> {
    let mut samples = Vec::new();
    while let Some(block) = audio.next_block().unwrap() {
        samples.extend_from_slice(block);
    }
    samples
}

fn open(name: &str) -> FileAudio {
    FileAudio::open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// The samples in a 16-bit WAV file's `data` chunk, as floating point.
fn wav_data(name: &str) -> Vec<f32> {
    let bytes = std::fs::read(fixture(name)).unwrap();
    let mut at = 12;
    loop {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            return bytes[at + 8..at + 8 + len]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| f32::from(i16::from_le_bytes(b)) / 32_768.0)
                .collect();
        }
        at += 8 + len + len % 2;
    }
}

#[test]
fn a_file_plays_at_its_own_rate_and_channels_for_its_probed_length() {
    for (name, rate, channels) in [
        ("wav-info-title.wav", 44_100, 2),
        ("wav-mono-16bit.wav", 44_100, 1),
        ("flac-vorbis-title.flac", 48_000, 1),
        ("flac-96k-24bit.flac", 96_000, 2),
        ("aiff-id3-title.aiff", 22_050, 2),
        ("ogg-vorbis-title.ogg", 44_100, 2),
        ("mp3-xing-id3-title.mp3", 44_100, 2),
        ("mp3-no-xing-header-vbr.mp3", 44_100, 2),
    ] {
        let mut audio = open(name);
        assert_eq!(audio.sample_rate(), rate, "{name}");
        assert_eq!(audio.channels(), channels, "{name}");
        let probe = burnarr_audio::probe(&fixture(name)).unwrap();
        let frames = rest(&mut audio).len() / usize::from(channels);
        assert_eq!(frames as u64, probe.frames, "{name}");
    }
}

#[test]
fn sixteen_bit_samples_come_out_unchanged() {
    let mut audio = open("wav-info-title.wav");
    assert_eq!(rest(&mut audio), wav_data("wav-info-title.wav"));
}

#[test]
fn surround_audio_is_mixed_down_to_stereo() {
    let mut audio = open("flac-5.1.flac");
    assert_eq!(audio.channels(), 2);
    assert_eq!(audio.sample_rate(), 48_000);
    let samples = rest(&mut audio);
    assert_eq!(samples.len(), 12_000 * 2);
    // The fixture's mono tone sits in the centre channel: it comes out of
    // both sides alike, and loud enough to hear.
    for (frame, lr) in samples.chunks(2).enumerate() {
        assert_eq!(lr[0], lr[1], "frame {frame}");
    }
    let peak = samples.iter().fold(0f32, |peak, s| peak.max(s.abs()));
    assert!(peak > 0.03 && peak <= 1.0, "peak {peak}");
}

#[test]
fn seeking_carries_on_from_that_frame() {
    let mut audio = open("wav-info-title.wav");
    audio.next_block().unwrap();
    audio.seek(11_025).unwrap();
    assert_eq!(
        rest(&mut audio),
        wav_data("wav-info-title.wav")[11_025 * 2..]
    );
}

#[test]
fn seeking_a_compressed_file_lands_on_the_frame_asked_for() {
    // 32 kHz stereo, 12,345 frames.
    let mut audio = open("flac-32k-odd-length.flac");
    audio.seek(6_000).unwrap();
    assert_eq!(rest(&mut audio).len(), (12_345 - 6_000) * 2);
}

#[test]
fn seeking_back_to_the_start_plays_it_all_again() {
    let mut audio = open("mp3-xing-id3-title.mp3");
    let whole = rest(&mut audio);
    audio.seek(0).unwrap();
    assert_eq!(rest(&mut audio).len(), whole.len());
}

#[test]
fn seeking_past_the_end_ends_it() {
    let mut audio = open("wav-info-title.wav");
    audio.seek(1_000_000).unwrap();
    assert!(rest(&mut audio).is_empty());
}

#[test]
fn a_missing_file_is_missing() {
    assert_eq!(
        FileAudio::open(&fixture("missing.wav")).err(),
        Some(ProbeError::Missing)
    );
}

#[test]
fn a_file_that_isnt_audio_is_unreadable() {
    assert_eq!(
        FileAudio::open(&fixture("not-audio.wav")).err(),
        Some(ProbeError::Unreadable)
    );
}
