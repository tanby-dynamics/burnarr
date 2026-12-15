//! A burnarr project: its tracks and what is known about each one.
//!
//! Pure and GPUI-free. Reading audio files happens elsewhere (`burnarr-audio`);
//! the results come back here through [`Project::set_read_state`].

mod natural;
mod selection;

use std::path::{Path, PathBuf};

pub use selection::{Mode, Nav, Selection};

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

/// Which way a move takes tracks: towards the start or the end of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// Why Move up or Move down is unavailable. Displays as the reason shown
/// beside the disabled control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveBlocked {
    NothingSelected,
    AtTop,
    AtBottom,
}

impl std::fmt::Display for MoveBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NothingSelected => "Select tracks to move",
            Self::AtTop => "Already at the top",
            Self::AtBottom => "Already at the bottom",
        })
    }
}

/// An ordered list of tracks.
#[derive(Clone, Debug, Default)]
pub struct Project {
    tracks: Vec<Track>,
    next_id: u64,
}

impl Project {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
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

    /// Moves each of the `selected` tracks one place up or down, past its
    /// unselected neighbour. Selected tracks never swap with each other, so
    /// a block already at the edge stays put: moving 2, 3 and 6 up leaves
    /// them at 1, 2 and 5. Returns false if nothing moved.
    pub fn move_tracks(&mut self, selected: &[TrackId], direction: Direction) -> bool {
        let mut is_selected = self.selected_flags(selected);
        let mut moved = false;
        let len = self.tracks.len();
        // Walk from the edge being moved towards, so an unselected track
        // carries on past a whole block of selected ones.
        for step in 1..len {
            let (a, b) = match direction {
                Direction::Up => (step - 1, step),
                Direction::Down => (len - 1 - step, len - step),
            };
            let (moving, neighbour) = match direction {
                Direction::Up => (b, a),
                Direction::Down => (a, b),
            };
            if is_selected[moving] && !is_selected[neighbour] {
                self.tracks.swap(a, b);
                is_selected.swap(a, b);
                moved = true;
            }
        }
        moved
    }

    /// Why moving the `selected` tracks would change nothing, if it would.
    pub fn move_blocked(&self, selected: &[TrackId], direction: Direction) -> Option<MoveBlocked> {
        let flags = self.selected_flags(selected);
        if !flags.contains(&true) {
            return Some(MoveBlocked::NothingSelected);
        }
        // Something moves exactly when a selected track has an unselected
        // neighbour on the side it moves towards.
        let can_move = flags.windows(2).any(|pair| match direction {
            Direction::Up => !pair[0] && pair[1],
            Direction::Down => pair[0] && !pair[1],
        });
        if can_move {
            return None;
        }
        Some(match direction {
            Direction::Up => MoveBlocked::AtTop,
            Direction::Down => MoveBlocked::AtBottom,
        })
    }

    /// Removes the given tracks from the project (their files are left
    /// alone) and returns the index the first of them had, or `None` if none
    /// of them was in the project.
    pub fn remove(&mut self, ids: &[TrackId]) -> Option<usize> {
        let first = self
            .tracks
            .iter()
            .position(|track| ids.contains(&track.id))?;
        self.tracks.retain(|track| !ids.contains(&track.id));
        Some(first)
    }

    fn selected_flags(&self, selected: &[TrackId]) -> Vec<bool> {
        self.tracks
            .iter()
            .map(|track| selected.contains(&track.id))
            .collect()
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

    /// A project of `n` tracks named "1".."n", and the ids of those numbered
    /// in `selected`.
    fn numbered(n: usize, selected: &[usize]) -> (Project, Vec<TrackId>) {
        let mut project = Project::new();
        let ids = project.add((1..=n).map(|i| PathBuf::from(i.to_string())));
        let selected = selected.iter().map(|&i| ids[i - 1]).collect();
        (project, selected)
    }

    fn order(project: &Project) -> Vec<usize> {
        project
            .tracks()
            .iter()
            .map(|t| t.file_name().parse().unwrap())
            .collect()
    }

    fn positions(project: &Project, ids: &[TrackId]) -> Vec<usize> {
        project
            .tracks()
            .iter()
            .enumerate()
            .filter(|(_, t)| ids.contains(&t.id()))
            .map(|(ix, _)| ix + 1)
            .collect()
    }

    #[test]
    fn moving_up_takes_each_selected_track_past_its_unselected_neighbour() {
        let (mut project, selected) = numbered(7, &[2, 3, 6]);
        assert!(project.move_tracks(&selected, Direction::Up));
        assert_eq!(order(&project), [2, 3, 1, 4, 6, 5, 7]);
        assert_eq!(positions(&project, &selected), [1, 2, 5]);
    }

    #[test]
    fn a_block_at_the_top_stays_put_while_the_rest_move_up() {
        let (mut project, selected) = numbered(7, &[1, 2, 5, 7]);
        assert!(project.move_tracks(&selected, Direction::Up));
        assert_eq!(order(&project), [1, 2, 3, 5, 4, 7, 6]);
    }

    #[test]
    fn moving_down_mirrors_moving_up() {
        let (mut project, selected) = numbered(7, &[2, 5, 6, 7]);
        assert!(project.move_tracks(&selected, Direction::Down));
        assert_eq!(order(&project), [1, 3, 2, 4, 5, 6, 7]);
        let (mut project, selected) = numbered(6, &[1, 3, 4]);
        assert!(project.move_tracks(&selected, Direction::Down));
        assert_eq!(order(&project), [2, 1, 5, 3, 4, 6]);
    }

    #[test]
    fn a_move_that_changes_nothing_says_why() {
        let (mut project, none) = numbered(3, &[]);
        assert_eq!(
            project.move_blocked(&none, Direction::Up),
            Some(MoveBlocked::NothingSelected)
        );
        assert!(!project.move_tracks(&none, Direction::Down));

        let (project, top) = numbered(3, &[1, 2]);
        assert_eq!(
            project.move_blocked(&top, Direction::Up),
            Some(MoveBlocked::AtTop)
        );
        assert_eq!(project.move_blocked(&top, Direction::Down), None);

        let (mut project, bottom) = numbered(3, &[3]);
        assert_eq!(
            project.move_blocked(&bottom, Direction::Down),
            Some(MoveBlocked::AtBottom)
        );
        assert!(!project.move_tracks(&bottom, Direction::Down));
        assert_eq!(order(&project), [1, 2, 3]);
    }

    #[test]
    fn removing_drops_the_tracks_and_reports_where_the_first_one_was() {
        let (mut project, selected) = numbered(6, &[5, 2, 3]);
        assert_eq!(project.remove(&selected), Some(1));
        assert_eq!(order(&project), [1, 4, 6]);
        let (mut project, none) = numbered(2, &[]);
        assert_eq!(project.remove(&none), None);
        assert_eq!(order(&project), [1, 2]);
    }

    #[test]
    fn move_blocked_reasons_read_as_the_spec_words_them() {
        assert_eq!(
            MoveBlocked::NothingSelected.to_string(),
            "Select tracks to move"
        );
        assert_eq!(MoveBlocked::AtTop.to_string(), "Already at the top");
        assert_eq!(MoveBlocked::AtBottom.to_string(), "Already at the bottom");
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
}
