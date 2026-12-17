use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use burnarr_project::{DiscLayout, SECTORS_PER_SECOND};

/// Progress as the drive reports it. IMAPI's counts cover the whole job,
/// lead-in and lead-out included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawProgress {
    /// Where the job starts: the lead-in, below LBA 0.
    pub start_lba: i64,
    /// Every sector the job writes.
    pub sector_count: u64,
    pub last_written_lba: i64,
}

impl RawProgress {
    /// How much of the job is written, from 0 to 1.
    pub fn fraction(&self) -> f64 {
        if self.sector_count == 0 {
            return 0.0;
        }
        let written = (self.last_written_lba - self.start_lba).max(0) as f64;
        (written / self.sector_count as f64).min(1.0)
    }

    /// Whether the job's last sector is written: what follows until the
    /// drive returns is Finishing.
    pub fn is_at_end(&self) -> bool {
        self.last_written_lba + 1 >= self.start_lba + self.sector_count as i64
    }
}

/// What the drive is writing, by where its last written sector falls in the
/// layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WritePart {
    /// Below LBA 0, including track 1's pregap.
    LeadIn,
    /// A track, 1-based, or the 2-second gap before it.
    Track { number: usize, of: usize },
    /// Past the last track.
    LeadOut,
}

impl WritePart {
    pub fn at(layout: &DiscLayout, lba: i64) -> Self {
        if lba < 0 {
            return WritePart::LeadIn;
        }
        let tracks = layout.tracks();
        tracks
            .iter()
            .position(|track| (lba as u64) < track.start_lba() + track.sectors())
            .map_or(WritePart::LeadOut, |ix| WritePart::Track {
                number: ix + 1,
                of: tracks.len(),
            })
    }
}

impl fmt::Display for WritePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WritePart::LeadIn => f.write_str("Writing lead-in"),
            WritePart::Track { number, of } => write!(f, "Writing track {number} of {of}"),
            WritePart::LeadOut => f.write_str("Writing lead-out"),
        }
    }
}

/// How long a stretch of progress the write speed is measured over: long
/// enough to smooth IMAPI2's half-second events, short enough to follow a
/// drive that changes speed.
const RATE_WINDOW: Duration = Duration::from_secs(5);

/// The shortest stretch worth estimating from.
const RATE_MIN_SPAN: Duration = Duration::from_secs(1);

/// Measures how fast the drive is really writing, from the LBAs it reports
/// over time. IMAPI2's own time fields are fixed values (#13), and its
/// `CurrentWriteSpeed` is what was asked for, not what happens.
#[derive(Clone, Debug, Default)]
pub struct RateMeter {
    /// Recent (time, last written LBA) samples, oldest first.
    samples: VecDeque<(Duration, i64)>,
}

impl RateMeter {
    /// Takes in a progress event seen at `at` (from any fixed start), and
    /// gives the estimate so far, once there's enough to go on.
    pub fn observe(&mut self, at: Duration, progress: RawProgress) -> Option<Estimate> {
        self.samples.push_back((at, progress.last_written_lba));
        while self
            .samples
            .front()
            .is_some_and(|&(t, _)| at.saturating_sub(t) > RATE_WINDOW)
        {
            self.samples.pop_front();
        }
        let &(t0, lba0) = self.samples.front()?;
        let span = at.checked_sub(t0)?;
        if span < RATE_MIN_SPAN {
            return None;
        }
        let rate = (progress.last_written_lba - lba0) as f64 / span.as_secs_f64();
        if rate <= 0. {
            return None;
        }
        let end = progress.start_lba + progress.sector_count as i64;
        let left = (end - progress.last_written_lba - 1).max(0) as f64;
        Some(Estimate::new(rate, Duration::from_secs_f64(left / rate)))
    }
}

/// The measured write speed and the time left at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    sectors_per_second: f64,
    remaining: Duration,
}

impl Estimate {
    pub fn new(sectors_per_second: f64, remaining: Duration) -> Self {
        Self {
            sectors_per_second,
            remaining,
        }
    }

    /// The speed as a CD multiple (75 sectors a second is 1×), rounded
    /// down.
    pub fn speed(&self) -> u32 {
        (self.sectors_per_second / SECTORS_PER_SECOND as f64).floor() as u32
    }

    pub fn remaining(&self) -> Duration {
        self.remaining
    }
}

impl fmt::Display for Estimate {
    /// "Writing at 48× · about 2 min left".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Writing at {}× · ", self.speed())?;
        let secs = self.remaining.as_secs_f64();
        if secs < 60. {
            f.write_str("less than a minute left")
        } else {
            write!(f, "about {} min left", (secs / 60.).round() as u64)
        }
    }
}
