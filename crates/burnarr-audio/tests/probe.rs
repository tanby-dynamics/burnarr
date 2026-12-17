//! `probe` against one fixture per format. The fixtures and how they were made
//! are in `tests/fixtures/` (`make-fixtures.ps1`); expected values come from
//! `ffprobe`, not from burnarr.

use std::path::PathBuf;

use burnarr_audio::{Probe, ProbeError, probe};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn probed(name: &str) -> Probe {
    probe(&fixture(name)).unwrap_or_else(|e| panic!("probing {name}: {e:?}"))
}

fn expect(name: &str, title: Option<&str>, frames: u64, sample_rate: u32, channels: u16) {
    assert_eq!(
        probed(name),
        Probe {
            title: title.map(str::to_owned),
            frames,
            sample_rate,
            channels,
        },
        "{name}"
    );
}

#[test]
fn wav_with_an_info_title() {
    expect(
        "wav-info-title.wav",
        Some("Wav Info Title"),
        22_050,
        44_100,
        2,
    );
}

#[test]
fn wav_with_its_title_in_an_id3_chunk() {
    expect(
        "wav-id3-chunk.wav",
        Some("Wav Id3 Title"),
        11_025,
        44_100,
        2,
    );
}

#[test]
fn flac_with_a_vorbis_comment_title() {
    expect(
        "flac-vorbis-title.flac",
        Some("Flac Title"),
        12_000,
        48_000,
        1,
    );
}

#[test]
fn ogg_vorbis_with_a_vorbis_comment_title() {
    expect("ogg-vorbis-title.ogg", Some("Ogg Title"), 22_050, 44_100, 2);
}

#[test]
fn aiff_with_an_id3_title() {
    expect("aiff-id3-title.aiff", Some("Aiff Title"), 11_025, 22_050, 2);
}

#[test]
fn mp3_with_a_xing_header_and_an_id3_title() {
    // The LAME tag's encoder delay and padding are cut: exactly 1 s.
    expect(
        "mp3-xing-id3-title.mp3",
        Some("Mp3 Title"),
        44_100,
        44_100,
        2,
    );
}

#[test]
fn mp3_without_a_xing_info_or_vbri_header_is_counted_packet_by_packet() {
    // 116 MPEG frames (ffprobe -count_frames) of 1,152 samples. Estimating from
    // the first frames, as Symphonia#638 does, gives about 4.6 s instead of 3.
    expect("mp3-no-xing-header-vbr.mp3", None, 116 * 1_152, 44_100, 2);
}

#[test]
fn mp3_without_a_header_whose_first_frames_are_large_is_counted_in_full() {
    // Estimating from the first, loud frames gives too short a length here.
    expect(
        "mp3-no-xing-header-loud-start.mp3",
        None,
        116 * 1_152,
        44_100,
        2,
    );
}

#[test]
fn surround_audio_reports_all_its_channels_rather_than_a_downmix() {
    // 5.1 FLAC, 0.25 s at 48 kHz: 12,000 frames, 6 channels (ffprobe).
    expect("flac-5.1.flac", None, 12_000, 48_000, 6);
}

#[test]
fn a_missing_file_is_missing() {
    assert_eq!(
        probe(&fixture("no-such-file.flac")),
        Err(ProbeError::Missing)
    );
}

#[test]
fn a_file_that_isnt_audio_is_unreadable() {
    assert_eq!(
        probe(&fixture("not-audio.wav")),
        Err(ProbeError::Unreadable)
    );
}

#[test]
fn only_the_supported_extensions_are_audio() {
    for name in ["a.wav", "a.FLAC", "a.mp3", "a.ogg", "a.aif", "a.Aiff"] {
        assert!(burnarr_audio::is_supported(&PathBuf::from(name)), "{name}");
    }
    for name in ["cover.jpg", "a.m4a", "a.opus", "wav", "a.wav.txt"] {
        assert!(!burnarr_audio::is_supported(&PathBuf::from(name)), "{name}");
    }
}
