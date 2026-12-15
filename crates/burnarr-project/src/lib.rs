//! A burnarr project: its tracks and what is known about each one.
//!
//! Pure and GPUI-free. Reading audio files happens elsewhere (`burnarr-audio`);
//! the results come back here through [`Project::set_read_state`].

mod layout;
mod natural;

use std::path::{Path, PathBuf};

pub use layout::{
    Capacity, CapacityLevel, DiscLayout, GAP_SECTORS, SAMPLES_PER_SECTOR, SECTORS_PER_SECOND,
    TrackLayout, layout,
};

/// Identifies one track in a project. Stable while the track exists, even as
/// tracks are added, moved or removed around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TrackId(u64);

impl TrackId {
    /// The id as a number, unique within its project.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// One entry in a project: an audio file, and what reading it found.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    id: TrackId,
    path: PathBuf,
    read_state: ReadState,
}

impl Track {
    pub fn id(&self) -> TrackId {
        self.id
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read_state(&self) -> &ReadState {
        &self.read_state
    }

    /// The tag title once read, otherwise the file's name.
    pub fn title(&self) -> &str {
        match &self.read_state {
            ReadState::Ready(TrackInfo {
                title: Some(title), ..
            }) if !title.trim().is_empty() => title,
            _ => self.file_name(),
        }
    }

    /// The file's name, without its folder.
    pub fn file_name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    /// The length once known.
    pub fn length(&self) -> Option<Length> {
        match &self.read_state {
            ReadState::Ready(info) => Some(info.length),
            _ => None,
        }
    }

    /// The length as shown in the track list: `mm:ss`, or "--:--" until known.
    pub fn length_text(&self) -> String {
        self.length()
            .map_or_else(|| "--:--".to_owned(), |length| length.to_string())
    }
}

/// What reading a track's file has found so far.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadState {
    /// The file is being read in the background.
    Reading,
    Ready(TrackInfo),
    Error(ReadError),
}

/// What reading a file found.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    /// The tag title, if the file has one.
    pub title: Option<String>,
    pub length: Length,
    pub channels: u16,
}

/// Why a track's file couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// No file at the track's path.
    Missing,
    /// The file is there but isn't audio burnarr can read.
    Unreadable,
}

/// Audio CD's sample rate, in samples per second per channel.
pub const CD_SAMPLE_RATE: u32 = 44_100;

/// The exact length of a track, in frames at its own sample rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Length {
    frames: u64,
    sample_rate: u32,
}

impl Length {
    pub fn new(frames: u64, sample_rate: u32) -> Self {
        Self {
            frames,
            sample_rate,
        }
    }

    pub fn frames(self) -> u64 {
        self.frames
    }

    pub fn sample_rate(self) -> u32 {
        self.sample_rate
    }

    /// The number of 44.1 kHz samples per channel this length becomes on the
    /// disc, rounded up. Conversion must produce exactly this many, because
    /// [`layout`] places the tracks by it.
    pub fn cd_samples(self) -> u64 {
        if self.sample_rate == 0 {
            return 0;
        }
        let samples = u128::from(self.frames) * u128::from(CD_SAMPLE_RATE);
        u64::try_from(samples.div_ceil(u128::from(self.sample_rate))).unwrap_or(u64::MAX)
    }

    /// Whole seconds, rounded down.
    pub fn whole_seconds(self) -> u64 {
        self.frames
            .checked_div(u64::from(self.sample_rate))
            .unwrap_or(0)
    }
}

/// `mm:ss`, or `h:mm:ss` past an hour, rounded down.
impl std::fmt::Display for Length {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let seconds = self.whole_seconds();
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours > 0 {
            write!(f, "{hours}:{minutes:02}:{seconds:02}")
        } else {
            write!(f, "{minutes:02}:{seconds:02}")
        }
    }
}

/// Whether a project's tracks play straight into each other, or with two
/// seconds of silence between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GapMode {
    #[default]
    Gapless,
    TwoSeconds,
}

/// An ordered list of tracks and a gap mode.
#[derive(Clone, Debug, Default)]
pub struct Project {
    tracks: Vec<Track>,
    next_id: u64,
    gap_mode: GapMode,
    changed: bool,
}

impl Project {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Gapless for a new project.
    pub fn gap_mode(&self) -> GapMode {
        self.gap_mode
    }

    /// Changes the gap mode, marking the project changed if it differs.
    pub fn set_gap_mode(&mut self, mode: GapMode) {
        if self.gap_mode != mode {
            self.gap_mode = mode;
            self.changed = true;
        }
    }

    /// Whether the project has changes that haven't been saved.
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// Appends files to the end as new tracks, sorted among themselves by
    /// path in natural order, and returns their ids in list order.
    /// Duplicates are allowed.
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Vec<TrackId> {
        let mut paths: Vec<PathBuf> = paths.into_iter().collect();
        paths.sort_by(|a, b| natural::cmp_paths(a, b));
        let mut ids = Vec::new();
        for path in paths {
            let id = TrackId(self.next_id);
            self.next_id += 1;
            self.tracks.push(Track {
                id,
                path,
                read_state: ReadState::Reading,
            });
            ids.push(id);
        }
        ids
    }

    /// Records what reading a track's file found. Returns false, changing
    /// nothing, if the track is no longer in the project.
    pub fn set_read_state(&mut self, id: TrackId, state: ReadState) -> bool {
        match self.tracks.iter_mut().find(|track| track.id == id) {
            Some(track) => {
                track.read_state = state;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(project: &Project) -> Vec<&str> {
        project
            .tracks()
            .iter()
            .map(|t| t.path().to_str().unwrap())
            .collect()
    }

    #[test]
    fn added_tracks_sort_by_path_in_natural_order() {
        let mut project = Project::new();
        project.add(
            [
                "D:/Mix/10 - y.flac",
                "D:/Mix/2 - x.flac",
                "D:/Mix/1 - w.flac",
            ]
            .map(PathBuf::from),
        );
        assert_eq!(
            paths(&project),
            [
                "D:/Mix/1 - w.flac",
                "D:/Mix/2 - x.flac",
                "D:/Mix/10 - y.flac"
            ]
        );
    }

    #[test]
    fn a_later_add_goes_to_the_end_and_may_repeat_files() {
        let mut project = Project::new();
        project.add(["D:/Mix/b.flac", "D:/Mix/c.flac"].map(PathBuf::from));
        let added = project.add(["D:/Mix/b.flac", "D:/Mix/a.flac"].map(PathBuf::from));
        assert_eq!(
            paths(&project),
            [
                "D:/Mix/b.flac",
                "D:/Mix/c.flac",
                "D:/Mix/a.flac",
                "D:/Mix/b.flac"
            ]
        );
        let ids: Vec<TrackId> = project.tracks().iter().map(Track::id).collect();
        assert_eq!(added, ids[2..]);
        assert_ne!(
            ids[0], ids[3],
            "each track has its own id, even for the same file"
        );
    }

    fn one_track(path: &str) -> (Project, TrackId) {
        let mut project = Project::new();
        let id = project.add([PathBuf::from(path)])[0];
        (project, id)
    }

    fn ready(title: Option<&str>, frames: u64, sample_rate: u32) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: title.map(str::to_owned),
            length: Length::new(frames, sample_rate),
            channels: 2,
        })
    }

    #[test]
    fn a_new_track_is_reading_and_shows_its_filename_and_no_length() {
        let (project, _) = one_track("D:/Music/Summer/04 Closer.flac");
        let track = &project.tracks()[0];
        assert_eq!(track.read_state(), &ReadState::Reading);
        assert_eq!(track.title(), "04 Closer.flac");
        assert_eq!(track.length_text(), "--:--");
    }

    #[test]
    fn a_read_track_shows_its_tag_title_and_length_rounded_down() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        // 3:25 and 43,000 of 44,100 frames: just short of 3:26.
        assert!(project.set_read_state(id, ready(Some("Closer"), 205 * 44_100 + 43_000, 44_100)));
        let track = &project.tracks()[0];
        assert_eq!(track.title(), "Closer");
        assert_eq!(track.length_text(), "03:25");
    }

    #[test]
    fn a_track_without_a_tag_title_falls_back_to_its_filename() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        project.set_read_state(id, ready(None, 44_100, 44_100));
        assert_eq!(project.tracks()[0].title(), "04 Closer.flac");
        project.set_read_state(id, ready(Some("  "), 44_100, 44_100));
        assert_eq!(project.tracks()[0].title(), "04 Closer.flac");
    }

    #[test]
    fn a_track_that_failed_to_read_shows_its_filename_and_no_length() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        project.set_read_state(id, ReadState::Error(ReadError::Unreadable));
        let track = &project.tracks()[0];
        assert_eq!(track.title(), "04 Closer.flac");
        assert_eq!(track.length_text(), "--:--");
    }

    #[test]
    fn a_read_for_a_track_no_longer_in_the_project_is_ignored() {
        let (mut project, _) = one_track("D:/Music/a.flac");
        let mut other = Project::new();
        other.add(["x", "y"].map(PathBuf::from));
        let stranger = other.tracks()[1].id();
        assert!(!project.set_read_state(stranger, ready(Some("x"), 1, 1)));
        assert_eq!(project.tracks()[0].read_state(), &ReadState::Reading);
    }

    #[test]
    fn lengths_show_as_minutes_and_seconds_or_hours_past_an_hour() {
        let text = |seconds: u64| Length::new(seconds * 48_000, 48_000).to_string();
        assert_eq!(text(0), "00:00");
        assert_eq!(text(59), "00:59");
        assert_eq!(text(59 * 60 + 59), "59:59");
        assert_eq!(text(3600), "1:00:00");
        assert_eq!(text(3600 + 5 * 60 + 7), "1:05:07");
        assert_eq!(Length::new(44_099, 44_100).to_string(), "00:00");
    }

    #[test]
    fn a_new_project_is_gapless_and_unchanged() {
        let project = Project::new();
        assert_eq!(project.gap_mode(), GapMode::Gapless);
        assert!(!project.is_changed());
    }

    #[test]
    fn changing_the_gap_mode_marks_the_project_changed() {
        let mut project = Project::new();
        project.set_gap_mode(GapMode::TwoSeconds);
        assert_eq!(project.gap_mode(), GapMode::TwoSeconds);
        assert!(project.is_changed());
    }

    #[test]
    fn choosing_the_gap_mode_it_already_has_is_not_a_change() {
        let mut project = Project::new();
        project.set_gap_mode(GapMode::Gapless);
        assert!(!project.is_changed());
    }
}
