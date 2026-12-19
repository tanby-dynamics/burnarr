//! What the fixtures are: which tracks, at which rates and lengths, cut
//! from one continuous tone (or, for the slow set, silent).

/// A file format the fixtures are written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wav,
    Flac,
}

/// What a piece sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Tone,
    Silence,
}

/// One track's file: where it sits in its set and how it's stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The file's path, relative to the output folder.
    pub file: String,
    pub format: Format,
    pub sound: Sound,
    pub sample_rate: u32,
    /// Where the piece starts in its set's audio, in seconds.
    pub start_seconds: u32,
    pub seconds: u32,
}

/// The tone's pitch, in hertz.
const HZ: u64 = 440;
/// The tone's peak, a quarter of full scale (−12 dBFS): easy to listen to.
const PEAK: f64 = 0.25 * i16::MAX as f64;

impl Piece {
    /// How many frames (samples per channel) the piece holds.
    pub fn frames(&self) -> u64 {
        u64::from(self.seconds) * u64::from(self.sample_rate)
    }

    /// The piece's samples (one channel; the files repeat it on both).
    /// Pieces start on whole seconds, where the tone has done a whole
    /// number of cycles, so each piece takes the tone up exactly where the
    /// one before it left off, whatever their rates.
    pub fn samples(&self) -> impl Iterator<Item = i16> + use<> {
        let rate = u64::from(self.sample_rate);
        let peak = match self.sound {
            Sound::Tone => PEAK,
            Sound::Silence => 0.,
        };
        (0..self.frames()).map(move |k| {
            // Kept as a whole-number fraction of a cycle so long pieces
            // lose no precision.
            let cycle = (HZ * k % rate) as f64 / rate as f64;
            (peak * (std::f64::consts::TAU * cycle).sin()).round() as i16
        })
    }
}

/// The tone set: one 60-second tone cut into three 20-second tracks
/// (1,500 sectors each, so the TOC reads 0, 1500, 3000). The middle one is
/// a 48 kHz FLAC, so a real burn resamples once, and any click at either of
/// its edges is audible.
pub fn tone_set() -> Vec<Piece> {
    let piece = |n: u32, format, sample_rate| Piece {
        file: match format {
            Format::Wav => format!("tone/{n:02} tone.wav"),
            Format::Flac => format!("tone/{n:02} tone 48k.flac"),
        },
        format,
        sound: Sound::Tone,
        sample_rate,
        start_seconds: (n - 1) * 20,
        seconds: 20,
    };
    vec![
        piece(1, Format::Wav, 44_100),
        piece(2, Format::Flac, 48_000),
        piece(3, Format::Wav, 44_100),
    ]
}

/// The full-length set: 79:53 of tone in eight 44.1 kHz WAVs (seven of
/// 10:00, one of 9:53), which with track 1's pregap fills 79:55: it fits an
/// 80-minute blank with a little to spare.
pub fn full_length_set() -> Vec<Piece> {
    let lengths = [600, 600, 600, 600, 600, 600, 600, 593];
    let mut start_seconds = 0;
    lengths
        .iter()
        .enumerate()
        .map(|(ix, &seconds)| {
            let piece = Piece {
                file: format!("full-length/{:02} full length.wav", ix + 1),
                format: Format::Wav,
                sound: Sound::Tone,
                sample_rate: 44_100,
                start_seconds,
                seconds,
            };
            start_seconds += seconds;
            piece
        })
        .collect()
}

/// The misfit set: the full-length set and 5 more seconds, exactly the
/// nominal 80:00. The capacity meter allows it, but no real 80-minute blank
/// holds it (one's last possible lead-out is 79:57.46), so setup's exact
/// check turns Burn off.
pub fn misfit_set() -> Vec<Piece> {
    let mut set = full_length_set();
    let last = set.last().expect("the full-length set has tracks");
    let start_seconds = last.start_seconds + last.seconds;
    set.push(Piece {
        file: "full-length/09 misfit.wav".into(),
        format: Format::Wav,
        sound: Sound::Tone,
        sample_rate: 44_100,
        start_seconds,
        seconds: 5,
    });
    set
}

/// The slow set: eight 9:00 tracks that take burnarr long enough to convert
/// for a person to act during Converting. The time goes on resampling: at a
/// prime rate, the resampler's FFT has no small factors to split into, so
/// 191,999 Hz takes several times as long as 192,000 Hz. Silence costs the
/// resampler as much as the tone would and takes almost no disk space as
/// FLAC. At 72 minutes it fits an 80-minute blank in either gap mode.
pub fn slow_set() -> Vec<Piece> {
    const SECONDS: u32 = 9 * 60;
    (0..8)
        .map(|ix| Piece {
            file: format!("slow/{:02} slow to convert.flac", ix + 1),
            format: Format::Flac,
            sound: Sound::Silence,
            sample_rate: 191_999,
            start_seconds: ix * SECONDS,
            seconds: SECONDS,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tone_set_is_three_20_second_tracks_with_a_48k_flac_in_the_middle() {
        let shape: Vec<_> = tone_set()
            .iter()
            .map(|p| (p.format, p.sample_rate, p.seconds))
            .collect();
        assert_eq!(
            shape,
            [
                (Format::Wav, 44_100, 20),
                (Format::Flac, 48_000, 20),
                (Format::Wav, 44_100, 20),
            ]
        );
    }

    /// Sectors a gapless project of these whole-second 44.1 kHz pieces
    /// fills, with track 1's 150-sector pregap.
    fn used_sectors(set: &[Piece]) -> u32 {
        assert!(set.iter().all(|p| p.sample_rate == 44_100));
        150 + set.iter().map(|p| p.seconds * 75).sum::<u32>()
    }

    #[test]
    fn the_full_length_set_fills_79_55_with_the_pregap() {
        let set = full_length_set();
        assert_eq!(used_sectors(&set), (79 * 60 + 55) * 75);
        assert!(set.iter().all(|p| p.format == Format::Wav));
        // It fits an 80-minute blank whose last possible lead-out is
        // 79:57.46 (359,821) even if that counts the 150-sector pregap.
        assert!(used_sectors(&set) <= 359_821);
    }

    #[test]
    fn the_misfit_set_is_the_full_length_set_and_5_more_seconds_filling_80_00() {
        let full = full_length_set();
        let misfit = misfit_set();
        assert_eq!(misfit[..full.len()], full[..]);
        assert_eq!(misfit.len(), full.len() + 1);
        assert_eq!(misfit.last().unwrap().seconds, 5);
        // Exactly the nominal 80:00 (so the capacity meter lets Burn on),
        // which is more than an 80-minute blank's 79:57.46 + pregap holds.
        assert_eq!(used_sectors(&misfit), 360_000);
        assert!(used_sectors(&misfit) > 359_821 + 150);
    }

    #[test]
    fn the_slow_set_fits_an_80_minute_blank_in_either_gap_mode() {
        let set = slow_set();
        assert_eq!(set.len(), 8);
        // 2-second gaps put 150 sectors before every track, the most either
        // mode uses. 359,821 is a real blank's last possible lead-out.
        let used: u32 = set.iter().map(|p| 150 + p.seconds * 75).sum();
        assert!(used <= 359_821, "{used} sectors");
    }

    #[test]
    fn the_slow_sets_rate_is_prime_so_resampling_it_has_no_shortcut() {
        for piece in slow_set() {
            let rate = piece.sample_rate;
            assert!((2..rate).all(|n| rate % n != 0), "{rate} Hz");
        }
    }

    #[test]
    fn the_long_sets_carry_the_tone_on_too() {
        for pair in misfit_set().windows(2) {
            assert_eq!(
                pair[0].start_seconds + pair[0].seconds,
                pair[1].start_seconds
            );
        }
    }

    #[test]
    fn each_piece_has_a_sample_per_frame_of_its_length_at_its_rate() {
        let lengths: Vec<_> = tone_set().iter().map(|p| p.samples().count()).collect();
        assert_eq!(lengths, [882_000, 960_000, 882_000]);
    }

    #[test]
    fn the_tone_is_440_hz() {
        let first = &tone_set()[0];
        let samples: Vec<i16> = first.samples().collect();
        // Two zero crossings a cycle, 440 cycles a second, for 20 seconds.
        let crossings = samples
            .windows(2)
            .filter(|w| (w[0] < 0) != (w[1] < 0))
            .count();
        assert!(
            (17_599..=17_601).contains(&crossings),
            "{crossings} crossings"
        );
    }

    #[test]
    fn the_pieces_follow_each_other_without_a_gap() {
        let set = tone_set();
        for pair in set.windows(2) {
            assert_eq!(
                pair[0].start_seconds + pair[0].seconds,
                pair[1].start_seconds
            );
        }
    }

    #[test]
    fn the_tone_carries_on_across_each_split_without_a_jump() {
        // Biggest step between neighbouring samples inside a piece: what
        // a smooth tone does at that rate.
        let steepest = |samples: &[i16]| {
            samples
                .windows(2)
                .map(|w| (i32::from(w[1]) - i32::from(w[0])).abs())
                .max()
                .unwrap()
        };
        let set = tone_set();
        for pair in set.windows(2) {
            let before: Vec<i16> = pair[0].samples().collect();
            let after: Vec<i16> = pair[1].samples().collect();
            let limit = steepest(&before).max(steepest(&after));
            let (last, first) = (*before.last().unwrap(), after[0]);
            let jump = (i32::from(first) - i32::from(last)).abs();
            assert!(
                jump <= limit,
                "{} → {}: jump {jump} > {limit}",
                pair[0].file,
                pair[1].file
            );
            // The tone keeps going the same way: rising or falling.
            let slope = |a: i16, b: i16| (i32::from(b) - i32::from(a)).signum();
            assert_eq!(
                slope(before[before.len() - 2], last),
                slope(last, first),
                "{} → {}",
                pair[0].file,
                pair[1].file
            );
        }
    }
}
