use std::fmt;

use burnarr_project::DiscLayout;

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
