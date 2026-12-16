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

/// The CD frames (stereo samples) each fixture converts to: ceil(frames ×
/// 44,100 / rate), with frames from `ffprobe`.
const CD_FRAMES: [(&str, usize); 12] = [
    ("wav-info-title.wav", 22_050),          // 44.1 kHz 16-bit stereo
    ("wav-id3-chunk.wav", 11_025),           // 44.1 kHz 16-bit stereo
    ("wav-mono-16bit.wav", 11_025),          // 44.1 kHz 16-bit mono
    ("wav-24bit.wav", 11_025),               // 44.1 kHz 24-bit stereo
    ("flac-vorbis-title.flac", 11_025),      // 48 kHz mono, 12,000 frames
    ("flac-96k-24bit.flac", 11_025),         // 96 kHz 24-bit stereo, 24,000 frames
    ("flac-32k-odd-length.flac", 17_013),    // 32 kHz stereo, 12,345 frames
    ("ogg-vorbis-title.ogg", 22_050),        // 44.1 kHz stereo
    ("aiff-id3-title.aiff", 22_050),         // 22.05 kHz stereo, 11,025 frames
    ("mp3-xing-id3-title.mp3", 44_100),      // 44.1 kHz stereo, LAME tag
    ("mp3-no-xing-header-vbr.mp3", 133_632), // 116 MPEG frames of 1,152
    // Symphonia#638 would cut this one short: no LAME tag, so gapless is off.
    ("mp3-no-xing-header-loud-start.mp3", 133_632),
];

#[test]
fn every_format_rate_and_channel_count_converts_to_its_exact_cd_length() {
    for (name, frames) in CD_FRAMES {
        assert_eq!(decode(name).len(), frames * 2, "{name}");
    }
}

#[test]
fn converted_lengths_agree_with_the_probed_lengths_layout_uses() {
    for (name, _) in CD_FRAMES {
        let probe = burnarr_audio::probe(&fixture(name)).unwrap();
        let cd_frames = (u128::from(probe.frames) * 44_100).div_ceil(u128::from(probe.sample_rate));
        assert_eq!(decode(name).len() as u128, cd_frames * 2, "{name}");
    }
}

#[test]
fn a_16_bit_44_1_khz_mono_source_passes_bit_exact_with_left_equal_to_right() {
    let samples = decode("wav-mono-16bit.wav");
    let doubled: Vec<i16> = wav_data("wav-mono-16bit.wav")
        .into_iter()
        .flat_map(|s| [s, s])
        .collect();
    assert_eq!(samples, doubled);
}

#[test]
fn a_resampled_mono_source_has_left_equal_to_right() {
    let samples = decode("flac-vorbis-title.flac");
    for (frame, lr) in samples.chunks(2).enumerate() {
        assert_eq!(lr[0], lr[1], "frame {frame}");
    }
}

#[test]
fn a_24_bit_source_is_dithered_to_16_bit() {
    // The 24-bit samples straight from the file, in 16-bit units.
    let bytes = std::fs::read(fixture("wav-24bit.wav")).unwrap();
    let data = &bytes[bytes.len() - 11_025 * 2 * 3..];
    let exact: Vec<f64> = data
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| f64::from(i32::from_le_bytes([0, a, b, c]) >> 8) / 256.0)
        .collect();
    let samples = decode("wav-24bit.wav");
    assert_eq!(samples.len(), exact.len());

    // TPDF dither adds at most ±1 LSB before rounding.
    for (ix, (&out, &x)) in samples.iter().zip(&exact).enumerate() {
        assert!(
            (f64::from(out) - x).abs() < 1.5,
            "sample {ix}: {out} vs {x}"
        );
    }
    // And it does add noise: plain rounding would match everywhere.
    let differ = samples
        .iter()
        .zip(&exact)
        .filter(|&(&out, &x)| f64::from(out) != x.round())
        .count();
    assert!(differ > exact.len() / 10, "only {differ} samples dithered");
}

/// The fixtures' tone, as ffmpeg's `sine` source makes it: 440 Hz starting at
/// phase 0, here at 44.1 kHz in 16-bit units.
fn tone(amplitude: f64, frame: usize) -> f64 {
    let t = frame as f64 / 44_100.0;
    32_768.0 * amplitude * (2.0 * std::f64::consts::PI * 440.0 * t).sin()
}

#[test]
fn resampled_sources_line_up_with_the_original_tone_once_the_delay_is_trimmed() {
    // `sine` is 1/8 of full scale; ffmpeg's mono-to-stereo upmix takes 3 dB off.
    let mono = 1.0 / 8.0;
    let stereo = mono / 2f64.sqrt();
    // Half a frame of delay left in puts the 440 Hz tone off by up to 128.
    for (name, amplitude) in [
        ("flac-vorbis-title.flac", mono),     // 48 kHz mono
        ("flac-96k-24bit.flac", stereo),      // 96 kHz stereo
        ("flac-32k-odd-length.flac", stereo), // 32 kHz stereo
        ("aiff-id3-title.aiff", stereo),      // 22.05 kHz stereo
    ] {
        let samples = decode(name);
        let frames = samples.len() / 2;
        // Skip the edges, where the tone starts and stops abruptly.
        for frame in 500..frames - 500 {
            let want = tone(amplitude, frame);
            for channel in 0..2 {
                let out = f64::from(samples[frame * 2 + channel]);
                assert!(
                    (out - want).abs() < 8.0,
                    "{name} frame {frame}: {out} vs {want}"
                );
            }
        }
    }
}

#[test]
fn a_resampled_source_streams_in_blocks_rather_than_whole() {
    // So a long file never sits in memory decoded.
    let mut audio = CdAudio::open(&fixture("flac-32k-odd-length.flac")).unwrap();
    let mut blocks = Vec::new();
    while let Some(block) = audio.next_block().unwrap() {
        blocks.push(block.len() / 2);
    }
    assert!(blocks.len() > 4, "{blocks:?}");
    assert!(blocks.iter().all(|&frames| frames <= 4_096), "{blocks:?}");
    assert_eq!(blocks.iter().sum::<usize>(), 17_013);
}

#[test]
fn surround_audio_is_refused() {
    assert_eq!(
        CdAudio::open(&fixture("flac-5.1.flac")).err(),
        Some(ConvertError::TooManyChannels)
    );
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
