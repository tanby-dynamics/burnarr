//! `CdAudio` against the fixtures: what a source decodes to as CD audio.

use std::path::PathBuf;

use burnarr_audio::{CdAudio, ConvertError};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Every interleaved sample `CdAudio` yields for a file.
fn decode(name: &str) -> Vec<i16> {
    let mut audio = CdAudio::open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let mut samples = Vec::new();
    while let Some(block) = audio.next_block().unwrap() {
        samples.extend_from_slice(block);
    }
    samples
}

/// The samples in a WAV file's `data` chunk, read straight from its bytes.
fn wav_data(name: &str) -> Vec<i16> {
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
                .map(|&b| i16::from_le_bytes(b))
                .collect();
        }
        at += 8 + len + len % 2;
    }
}

#[test]
fn a_44_1_khz_16_bit_stereo_source_passes_through_bit_exact() {
    let samples = decode("wav-info-title.wav");
    assert_eq!(samples.len(), 22_050 * 2);
    assert_eq!(samples, wav_data("wav-info-title.wav"));
}

#[test]
fn a_missing_file_is_missing() {
    assert_eq!(
        CdAudio::open(&fixture("missing.wav")).err(),
        Some(ConvertError::Missing)
    );
}

#[test]
fn a_file_that_isnt_audio_is_unreadable() {
    assert_eq!(
        CdAudio::open(&fixture("not-audio.wav")).err(),
        Some(ConvertError::Unreadable)
    );
}
