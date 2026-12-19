//! Writing a piece to its file: 16-bit stereo WAV, or FLAC.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::sets::{Format, Piece};

/// Writes `piece` under `root` at its path, making its folder. Both
/// channels carry the same tone. Samples are streamed, so the long pieces
/// never sit in memory.
pub fn write_piece(piece: &Piece, root: &Path) -> io::Result<()> {
    let path = root.join(&piece.file);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut out = BufWriter::new(File::create(&path)?);
    match piece.format {
        Format::Wav => wav(piece, &mut out)?,
        Format::Flac => flac(piece, &mut out)?,
    }
    out.flush()
}

const CHANNELS: u16 = 2;

/// A canonical 16-bit PCM WAV.
fn wav(piece: &Piece, out: &mut impl Write) -> io::Result<()> {
    let frames = u32::try_from(piece.frames()).expect("a WAV holds under 4 GB");
    let block_align = CHANNELS * 2;
    let data_bytes = frames * u32::from(block_align);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?; // PCM
    out.write_all(&CHANNELS.to_le_bytes())?;
    out.write_all(&piece.sample_rate.to_le_bytes())?;
    out.write_all(&(piece.sample_rate * u32::from(block_align)).to_le_bytes())?;
    out.write_all(&block_align.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_bytes.to_le_bytes())?;
    for sample in piece.samples() {
        let bytes = sample.to_le_bytes();
        out.write_all(&bytes)?;
        out.write_all(&bytes)?;
    }
    Ok(())
}

/// Samples per FLAC block.
const BLOCK: usize = 4096;

/// A 16-bit stereo FLAC with every subframe stored verbatim, or as one
/// value when its samples are all the same: silence takes almost no space,
/// the tone isn't compressed, and any decoder reads both.
fn flac(piece: &Piece, out: &mut impl Write) -> io::Result<()> {
    let total = piece.frames();
    out.write_all(b"fLaC")?;
    // STREAMINFO, the only (so last) metadata block: 34 bytes.
    out.write_all(&[0x80, 0, 0, 34])?;
    out.write_all(&(BLOCK as u16).to_be_bytes())?; // min block size
    out.write_all(&(BLOCK as u16).to_be_bytes())?; // max block size
    out.write_all(&[0; 6])?; // min and max frame size: unknown
    // Sample rate (20 bits), channels − 1 (3), bits per sample − 1 (5),
    // total samples (36).
    let packed =
        (u64::from(piece.sample_rate) << 44) | (u64::from(CHANNELS - 1) << 41) | (15 << 36) | total;
    out.write_all(&packed.to_be_bytes())?;
    out.write_all(&[0; 16])?; // MD5: not computed

    let mut samples = piece.samples();
    for number in 0.. {
        let block: Vec<i16> = samples.by_ref().take(BLOCK).collect();
        if block.is_empty() {
            break;
        }
        out.write_all(&flac_frame(number, &block, piece.sample_rate))?;
    }
    Ok(())
}

fn flac_frame(number: u64, block: &[i16], sample_rate: u32) -> Vec<u8> {
    // Sync code, fixed block size.
    let mut frame = vec![0xFF, 0xF8];
    let size_code = if block.len() == BLOCK { 0b1100 } else { 0b0111 };
    let rate_code = match sample_rate {
        32_000 => 0b1000,
        44_100 => 0b1001,
        48_000 => 0b1010,
        96_000 => 0b1011,
        _ => 0b0000, // from STREAMINFO
    };
    frame.push((size_code << 4) | rate_code);
    // Left/right stored independently, 16 bits per sample.
    frame.push(0x18);
    frame.extend(utf8_number(number));
    if size_code == 0b0111 {
        frame.extend_from_slice(&(block.len() as u16 - 1).to_be_bytes());
    }
    frame.push(crc8(&frame));
    // A constant or verbatim subframe with no wasted bits, the same for
    // each channel.
    let constant = block.iter().all(|sample| *sample == block[0]);
    let (kind, stored) = if constant {
        (0x00, &block[..1])
    } else {
        (0x02, block)
    };
    let mut subframe = vec![kind];
    subframe.extend(stored.iter().flat_map(|sample| sample.to_be_bytes()));
    for _ in 0..CHANNELS {
        frame.extend_from_slice(&subframe);
    }
    let crc = crc16(&frame);
    frame.extend_from_slice(&crc.to_be_bytes());
    frame
}

/// The frame number as FLAC codes it: like UTF-8, extended to 36 bits.
fn utf8_number(n: u64) -> Vec<u8> {
    if n < 0x80 {
        return vec![n as u8];
    }
    // Continuation bytes carry 6 bits each; the lead byte has fewer.
    let mut tail = Vec::new();
    let mut rest = n;
    let mut lead_bits = 6; // a lead byte with one continuation holds 5
    loop {
        tail.push(0x80 | (rest & 0x3F) as u8);
        rest >>= 6;
        lead_bits -= 1;
        if rest < (1 << lead_bits) {
            break;
        }
    }
    let marker = !(0xFFu8 >> (tail.len() + 1));
    let mut bytes = vec![marker | rest as u8];
    bytes.extend(tail.iter().rev());
    bytes
}

fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |mut crc, &byte| {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
        crc
    })
}

fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |mut crc, &byte| {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
        crc
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use burnarr_audio::{CdAudio, probe};

    use super::*;
    use crate::sets::{Format, Sound, slow_set, tone_set};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("burnarr-fixtures-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Every sample burnarr would burn from the file at 44.1 kHz (left
    /// channel), checking both channels match.
    fn burned(path: &Path) -> Vec<i16> {
        let mut audio = CdAudio::open(path).unwrap();
        let mut left = Vec::new();
        while let Some(block) = audio.next_block().unwrap() {
            for frame in block.chunks(2) {
                assert_eq!(frame[0], frame[1], "both channels carry the tone");
                left.push(frame[0]);
            }
        }
        left
    }

    #[test]
    fn each_tone_file_reads_back_at_its_rate_and_length_in_stereo() {
        let dir = TempDir::new("tone");
        for piece in tone_set() {
            write_piece(&piece, &dir.0).unwrap();
            let read = probe(&dir.0.join(&piece.file)).unwrap();
            assert_eq!(
                (read.sample_rate, read.frames, read.channels),
                (
                    piece.sample_rate,
                    u64::from(piece.seconds * piece.sample_rate),
                    2
                ),
                "{}",
                piece.file
            );
            // Untagged, so the checklist's HW-10 burns without CD-Text.
            assert_eq!((read.title, read.artist), (None, None), "{}", piece.file);
        }
    }

    #[test]
    fn each_slow_file_reads_back_at_its_rate_and_length_and_is_small() {
        let dir = TempDir::new("slow");
        let piece = &slow_set()[0];
        write_piece(piece, &dir.0).unwrap();
        let path = dir.0.join(&piece.file);
        let read = probe(&path).unwrap();
        assert_eq!(
            (read.sample_rate, read.frames, read.channels),
            (191_999, 9 * 60 * 191_999, 2)
        );
        // Stored sample by sample, it would be over 400 MB.
        assert!(std::fs::metadata(&path).unwrap().len() < 1_000_000);
    }

    #[test]
    fn a_silent_flac_decodes_to_silence_of_its_full_length() {
        let dir = TempDir::new("silent");
        let piece = Piece {
            file: "silent.flac".into(),
            format: Format::Flac,
            sound: Sound::Silence,
            sample_rate: 44_100,
            start_seconds: 0,
            seconds: 5,
        };
        write_piece(&piece, &dir.0).unwrap();
        assert_eq!(burned(&dir.0.join("silent.flac")), vec![0; 5 * 44_100]);
    }

    #[test]
    fn a_44k_wav_or_flac_holds_the_tones_samples_exactly() {
        let dir = TempDir::new("exact");
        for (format, file) in [(Format::Wav, "a.wav"), (Format::Flac, "a.flac")] {
            // Over 128 FLAC blocks (a two-byte frame number), the last short.
            let piece = Piece {
                file: file.into(),
                format,
                sound: Sound::Tone,
                sample_rate: 44_100,
                start_seconds: 3,
                seconds: 13,
            };
            write_piece(&piece, &dir.0).unwrap();
            let expected: Vec<i16> = piece.samples().collect();
            assert_eq!(burned(&dir.0.join(file)), expected, "{file}");
        }
    }
}
