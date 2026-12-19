//! Where each track goes on the disc, and how much of the disc the project
//! fills. Everything is counted in sectors: 588 stereo samples, 1/75 s.

use crate::{GapMode, Project, TrackId};

/// Stereo samples in one sector (2,352 bytes).
pub const SAMPLES_PER_SECTOR: u64 = 588;
/// Sectors in one second.
pub const SECTORS_PER_SECOND: u64 = 75;
/// The two seconds of silence before track 1, and between tracks in
/// 2-second mode.
pub const GAP_SECTORS: u64 = 2 * SECTORS_PER_SECOND;

/// Where the project's tracks go on the disc. Only tracks whose length is
/// known are placed, in project order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscLayout {
    tracks: Vec<TrackLayout>,
    gap_mode: GapMode,
}

/// One track's place on the disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackLayout {
    id: TrackId,
    start_lba: u64,
    sectors: u64,
    carried_samples: u64,
}

impl TrackLayout {
    pub fn id(&self) -> TrackId {
        self.id
    }

    /// The first sector of the track's audio. Track 1 starts at LBA 0, right
    /// after its 2-second pregap.
    pub fn start_lba(&self) -> u64 {
        self.start_lba
    }

    /// The whole sectors the track fills, padding included.
    pub fn sectors(&self) -> u64 {
        self.sectors
    }

    /// Samples from the end of the previous track that open this one
    /// (gapless only; always 0 with 2-second gaps).
    pub fn carried_samples(&self) -> u64 {
        self.carried_samples
    }
}

impl DiscLayout {
    pub fn tracks(&self) -> &[TrackLayout] {
        &self.tracks
    }

    /// The gap mode the tracks were placed by.
    pub fn gap_mode(&self) -> GapMode {
        self.gap_mode
    }

    /// Sectors the project fills: track 1's pregap (when there is a track),
    /// the tracks, and any gaps between them. Lead-in and lead-out never
    /// count.
    pub fn used_sectors(&self) -> u64 {
        self.tracks
            .last()
            .map_or(0, |last| GAP_SECTORS + last.start_lba + last.sectors)
    }
}

impl DiscLayout {
    /// How much of a nominal 80-minute CD-R this layout fills.
    pub fn capacity(&self) -> Capacity {
        Capacity {
            used: self.used_sectors(),
        }
    }
}

/// How much of a nominal 80-minute CD-R a project fills. Times round in the
/// user's safe direction: used and over up, spare down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capacity {
    used: u64,
}

/// Which colour the capacity meter shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityLevel {
    /// Up to 74:00: fits any CD-R.
    Fits,
    /// Past 74:00 up to and including 80:00: fits only an 80-minute CD-R.
    Tight,
    /// Past 80:00: won't fit, and Burn is off.
    Over,
}

impl Capacity {
    /// A nominal 80-minute CD-R, in sectors.
    pub const DISC_SECTORS: u64 = 80 * 60 * SECTORS_PER_SECOND;
    /// A 74-minute CD-R, in sectors: where the meter's tick sits.
    pub const TIGHT_SECTORS: u64 = 74 * 60 * SECTORS_PER_SECOND;
    /// Where the 74:00 tick sits along the meter, from 0 to 1.
    pub const TICK: f32 = 74. / 80.;

    pub fn used_sectors(&self) -> u64 {
        self.used
    }

    pub fn level(&self) -> CapacityLevel {
        if self.used > Self::DISC_SECTORS {
            CapacityLevel::Over
        } else if self.used > Self::TIGHT_SECTORS {
            CapacityLevel::Tight
        } else {
            CapacityLevel::Fits
        }
    }

    /// Used time, rounded up.
    pub fn used_text(&self) -> String {
        time_text(self.used.div_ceil(SECTORS_PER_SECOND))
    }

    /// Time left on the disc, rounded down; "00:00" when full or over.
    pub fn spare_text(&self) -> String {
        time_text(Self::DISC_SECTORS.saturating_sub(self.used) / SECTORS_PER_SECOND)
    }

    /// How far past 80:00 the project runs, rounded up, or `None` if it fits.
    pub fn over_by_text(&self) -> Option<String> {
        let over = self
            .used
            .checked_sub(Self::DISC_SECTORS)
            .filter(|&s| s > 0)?;
        Some(time_text(over.div_ceil(SECTORS_PER_SECOND)))
    }

    /// How far along the meter the fill reaches, from 0 to 1 (full when over).
    pub fn fill(&self) -> f32 {
        (self.used.min(Self::DISC_SECTORS) as f64 / Self::DISC_SECTORS as f64) as f32
    }
}

/// `mm:ss`, with minutes running past 59 as on a CD player (an 80-minute
/// disc reads 80:00), then `h:mm:ss` once minutes would need three digits.
pub fn time_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes > 99 {
        format!("{}:{:02}:{:02}", seconds / 3600, minutes % 60, seconds % 60)
    } else {
        format!("{minutes:02}:{:02}", seconds % 60)
    }
}

/// Places the project's tracks on the disc, by its gap mode.
pub fn layout(project: &Project) -> DiscLayout {
    let known: Vec<(TrackId, u64)> = project
        .tracks()
        .iter()
        .filter_map(|track| Some((track.id(), track.length()?.cd_samples())))
        .collect();
    let gapless = project.gap_mode() == GapMode::Gapless;
    let mut tracks = Vec::with_capacity(known.len());
    let mut next_lba = 0;
    let mut carried = 0;
    for (ix, &(id, samples)) in known.iter().enumerate() {
        let last = ix + 1 == known.len();
        let total = carried + samples;
        // Gapless leaves a part-sector for the next track to finish; every
        // other track end is padded with silence to a whole sector.
        let sectors = if gapless && !last {
            total / SAMPLES_PER_SECTOR
        } else {
            total.div_ceil(SAMPLES_PER_SECTOR)
        };
        tracks.push(TrackLayout {
            id,
            start_lba: next_lba,
            sectors,
            carried_samples: carried,
        });
        next_lba += sectors;
        if gapless {
            carried = total % SAMPLES_PER_SECTOR;
        } else {
            next_lba += GAP_SECTORS;
        }
    }
    DiscLayout {
        tracks,
        gap_mode: project.gap_mode(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{Length, ReadError, ReadState, TrackInfo};

    /// A project whose tracks are 44.1 kHz and this many samples long.
    fn project(mode: GapMode, samples: &[u64]) -> Project {
        let mut project = Project::new();
        let ids = project.add((0..samples.len()).map(|i| PathBuf::from(format!("{i:02}.wav"))));
        for (&id, &n) in ids.iter().zip(samples) {
            project.set_read_state(id, ready(Length::new(n, 44_100)));
        }
        project.set_gap_mode(mode);
        project
    }

    fn ready(length: Length) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: None,
            artist: None,
            length,
            channels: 2,
        })
    }

    /// (start LBA, sectors, carried samples) per track.
    fn placed(layout: &DiscLayout) -> Vec<(u64, u64, u64)> {
        layout
            .tracks()
            .iter()
            .map(|t| (t.start_lba(), t.sectors(), t.carried_samples()))
            .collect()
    }

    #[test]
    fn gapless_carries_leftover_samples_into_the_next_track_and_pads_only_the_last() {
        // 1000 = 1 sector + 412 left over; 412 + 1000 = 2 sectors + 236;
        // 236 + 200 = 436, padded to 1 sector.
        let layout = layout(&project(GapMode::Gapless, &[1000, 1000, 200]));
        assert_eq!(placed(&layout), [(0, 1, 0), (1, 2, 412), (3, 1, 236)]);
        // ceil(2200 / 588) = 4 sectors of audio, after the 150-sector pregap.
        assert_eq!(layout.used_sectors(), 154);
    }

    #[test]
    fn two_second_gaps_pad_each_track_and_put_150_sectors_between_tracks() {
        let layout = layout(&project(GapMode::TwoSeconds, &[1000, 1000, 200]));
        assert_eq!(placed(&layout), [(0, 2, 0), (152, 2, 0), (304, 1, 0)]);
        // 150 pregap + 5 sectors of audio + 2 gaps of 150.
        assert_eq!(layout.used_sectors(), 455);
    }

    #[test]
    fn a_whole_number_of_sectors_needs_no_padding_in_either_mode() {
        for mode in [GapMode::Gapless, GapMode::TwoSeconds] {
            let layout = layout(&project(mode, &[588 * 3]));
            assert_eq!(placed(&layout), [(0, 3, 0)], "{mode:?}");
            assert_eq!(layout.used_sectors(), 153, "{mode:?}");
        }
    }

    #[test]
    fn an_empty_project_uses_nothing_not_even_the_pregap() {
        for mode in [GapMode::Gapless, GapMode::TwoSeconds] {
            let layout = layout(&project(mode, &[]));
            assert!(layout.tracks().is_empty());
            assert_eq!(layout.used_sectors(), 0);
        }
    }

    #[test]
    fn only_tracks_with_a_known_length_are_placed() {
        let mut project = project(GapMode::TwoSeconds, &[588, 588]);
        let ids = project.add(["reading.wav", "missing.wav"].map(PathBuf::from));
        project.set_read_state(ids[1], ReadState::Error(ReadError::Missing));
        let layout = layout(&project);
        assert_eq!(placed(&layout), [(0, 1, 0), (151, 1, 0)]);
        assert_eq!(layout.used_sectors(), 150 + 2 + 150);

        let mut unread = Project::new();
        unread.add([PathBuf::from("reading.wav")]);
        assert_eq!(super::layout(&unread).used_sectors(), 0);
    }

    #[test]
    fn error_rows_with_a_known_length_still_count() {
        let mut project = Project::new();
        let ids = project.add(["short.wav", "surround.flac"].map(PathBuf::from));
        // One second: too short to burn.
        project.set_read_state(ids[0], ready(Length::new(44_100, 44_100)));
        // Ten seconds of 5.1.
        project.set_read_state(
            ids[1],
            ReadState::Ready(TrackInfo {
                title: None,
                artist: None,
                length: Length::new(441_000, 44_100),
                channels: 6,
            }),
        );
        assert!(project.tracks().iter().all(|t| t.problem().is_some()));
        assert_eq!(layout(&project).used_sectors(), 150 + 75 + 750);
    }

    #[test]
    fn other_sample_rates_are_counted_as_they_will_be_converted_to_44_1_khz() {
        let mut project = Project::new();
        let ids = project.add(["a.flac", "b.flac"].map(PathBuf::from));
        // One second at 48 kHz is 44,100 samples: exactly 75 sectors.
        project.set_read_state(ids[0], ready(Length::new(48_000, 48_000)));
        // One frame at 96 kHz is under one CD sample, rounded up to one.
        project.set_read_state(ids[1], ready(Length::new(1, 96_000)));
        let layout = layout(&project);
        assert_eq!(placed(&layout), [(0, 75, 0), (75, 1, 0)]);
    }

    /// The capacity of a one-track project that uses exactly `used` sectors.
    fn using(used: u64) -> Capacity {
        layout(&project(GapMode::Gapless, &[(used - 150) * 588])).capacity()
    }

    const MINUTE: u64 = 60 * 75;

    #[test]
    fn an_empty_project_shows_nothing_used_and_the_whole_disc_spare() {
        let capacity = layout(&Project::new()).capacity();
        assert_eq!(capacity.used_text(), "00:00");
        assert_eq!(capacity.spare_text(), "80:00");
        assert_eq!(capacity.level(), CapacityLevel::Fits);
        assert_eq!(capacity.fill(), 0.0);
    }

    #[test]
    fn used_rounds_up_and_spare_rounds_down() {
        // The pregap and one sector: 2 s and 1/75 s.
        let capacity = using(151);
        assert_eq!(capacity.used_text(), "00:03");
        assert_eq!(capacity.spare_text(), "79:57");
        assert_eq!(capacity.over_by_text(), None);
    }

    #[test]
    fn times_count_minutes_up_to_the_disc_and_beyond_then_hours_past_99_59() {
        // Like a CD player, 80:00 stays in minutes, as all the capacity copy
        // reads ("84:02 / 80:00"); hours appear once minutes need 3 digits.
        assert_eq!(using(60 * MINUTE + 75 + 1).used_text(), "60:02");
        assert_eq!(using(60 * MINUTE).spare_text(), "20:00");
        assert_eq!(using(100 * MINUTE - 75).used_text(), "99:59");
        assert_eq!(using(100 * MINUTE).used_text(), "1:40:00");
        assert_eq!(
            using(125 * MINUTE + 1).over_by_text().as_deref(),
            Some("45:01")
        );
        assert_eq!(using(200 * MINUTE).used_text(), "3:20:00");
    }

    #[test]
    fn the_level_is_fits_up_to_74_minutes_tight_up_to_80_and_over_past_80() {
        assert_eq!(using(74 * MINUTE).level(), CapacityLevel::Fits);
        assert_eq!(using(74 * MINUTE + 1).level(), CapacityLevel::Tight);
        assert_eq!(using(80 * MINUTE).level(), CapacityLevel::Tight);
        assert_eq!(using(80 * MINUTE + 1).level(), CapacityLevel::Over);
    }

    #[test]
    fn exactly_full_is_not_over() {
        let capacity = using(80 * MINUTE);
        assert_eq!(capacity.used_text(), "80:00");
        assert_eq!(capacity.spare_text(), "00:00");
        assert_eq!(capacity.over_by_text(), None);
        assert_eq!(capacity.fill(), 1.0);
    }

    #[test]
    fn over_by_rounds_up_so_it_never_reads_zero() {
        let capacity = using(80 * MINUTE + 1);
        assert_eq!(capacity.over_by_text().as_deref(), Some("00:01"));
        assert_eq!(capacity.used_text(), "80:01");
        assert_eq!(capacity.spare_text(), "00:00");
        assert_eq!(capacity.fill(), 1.0);

        let capacity = using(84 * MINUTE + 2 * 75);
        assert_eq!(capacity.over_by_text().as_deref(), Some("04:02"));
        assert_eq!(capacity.used_text(), "84:02");
    }

    #[test]
    fn the_meter_fills_in_proportion_to_80_minutes_with_its_tick_at_74() {
        assert_eq!(using(40 * MINUTE).fill(), 0.5);
        assert_eq!(Capacity::TICK, 0.925);
    }
}
