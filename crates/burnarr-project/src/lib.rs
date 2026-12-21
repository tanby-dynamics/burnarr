//! A burnarr project: its tracks and what is known about each one.
//!
//! Pure and GPUI-free. Reading audio files happens elsewhere (`burnarr-audio`);
//! the results come back here through [`Project::set_read_state`].

mod adapted_text;
mod album_title;
mod burn_blocked;
mod file;
mod layout;
mod natural;
mod selection;
mod typed_text;

use std::path::{Path, PathBuf};

pub use adapted_text::AdaptedText;
pub use album_title::AlbumTitle;
pub use burn_blocked::{BurnBlocked, MAX_TRACKS};
pub use file::{EXTENSION, OpenError, project_name, suggested_file_name, with_extension};
pub use layout::{
    Capacity, CapacityLevel, DiscLayout, GAP_SECTORS, SAMPLES_PER_SECTOR, SECTORS_PER_SECOND,
    TrackLayout, layout, time_text,
};
pub use selection::{Mode, Nav, Selection};
pub use typed_text::{Artist, TextKind, TrackTitle, TypedTextError};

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

/// One entry in a project: an audio file, what reading it found, and the
/// title and artist the user typed for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    id: TrackId,
    path: PathBuf,
    read_state: ReadState,
    typed_title: Option<TrackTitle>,
    typed_artist: Option<Artist>,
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

    /// The Track title: the typed one, else the tag's once read, else the
    /// file's name.
    pub fn title(&self) -> &str {
        self.own_title().unwrap_or_else(|| self.file_name())
    }

    /// The Track title as the Disc gets it, before CD-Text adapts it: a
    /// title from the file's name has no extension there.
    pub fn disc_title(&self) -> &str {
        self.own_title().unwrap_or_else(|| self.file_name_on_disc())
    }

    /// Whether the track has a typed or tagged title or artist.
    fn has_own_text(&self) -> bool {
        self.own_title().is_some() || self.own_artist().is_some()
    }

    fn own_title(&self) -> Option<&str> {
        self.typed_title
            .as_ref()
            .map(TrackTitle::as_str)
            .or_else(|| self.tag_title())
    }

    /// The track's own artist: the typed one, else the tag's once read. The
    /// Track artist also falls back to the Album artist: see
    /// [`Project::track_artist`].
    pub fn own_artist(&self) -> Option<&str> {
        self.typed_artist
            .as_ref()
            .map(Artist::as_str)
            .or_else(|| self.tag_artist())
    }

    /// The title the user typed, if any.
    pub fn typed_title(&self) -> Option<&TrackTitle> {
        self.typed_title.as_ref()
    }

    /// The artist the user typed, if any.
    pub fn typed_artist(&self) -> Option<&Artist> {
        self.typed_artist.as_ref()
    }

    /// The file's tag title, once read, if it has a non-blank one.
    pub fn tag_title(&self) -> Option<&str> {
        self.tag(|info| info.title.as_deref())
    }

    /// The file's tag artist, once read, if it has a non-blank one.
    pub fn tag_artist(&self) -> Option<&str> {
        self.tag(|info| info.artist.as_deref())
    }

    fn tag(&self, value: impl Fn(&TrackInfo) -> Option<&str>) -> Option<&str> {
        match &self.read_state {
            ReadState::Ready(info) => value(info).map(str::trim).filter(|text| !text.is_empty()),
            _ => None,
        }
    }

    /// The file's name, without its folder.
    pub fn file_name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    /// What the Disc gets for a title that comes from the file's name: the
    /// name without its folder or extension.
    pub fn file_name_on_disc(&self) -> &str {
        self.path
            .file_stem()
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

    /// Why this track can't be burned, if it can't. A track still being read
    /// has no problem yet.
    pub fn problem(&self) -> Option<Problem> {
        match &self.read_state {
            ReadState::Reading => None,
            ReadState::Error(ReadError::Missing) => Some(Problem::Missing),
            ReadState::Error(ReadError::Unreadable) => Some(Problem::Unreadable),
            // Rejected, never downmixed.
            ReadState::Ready(info) if info.channels > MAX_CHANNELS => {
                Some(Problem::TooManyChannels)
            }
            // Never padded: a CD track is at least 4 seconds.
            ReadState::Ready(info)
                if info.length.frames() < MIN_SECONDS * u64::from(info.length.sample_rate()) =>
            {
                Some(Problem::TooShort)
            }
            ReadState::Ready(_) => None,
        }
    }

    /// The red reason an error row shows in place of its file name.
    pub fn problem_text(&self) -> Option<String> {
        self.problem().map(|problem| match problem {
            Problem::Missing => format!("File not found · {}", self.path.display()),
            Problem::Unreadable => "Can't read this file".to_owned(),
            Problem::TooShort => "Shorter than 4 seconds, too short to burn".to_owned(),
            Problem::TooManyChannels => {
                "5.1 audio isn't supported, only mono and stereo".to_owned()
            }
        })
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
    /// The tag artist, if the file has one.
    pub artist: Option<String>,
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

/// The shortest track a CD can hold (300 sectors).
const MIN_SECONDS: u64 = 4;
/// Mono and stereo only.
const MAX_CHANNELS: u16 = 2;

/// Why a track can't be burned. Its row shows as an error row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No file at the track's path.
    Missing,
    /// The file is there but isn't audio burnarr can read.
    Unreadable,
    /// Under 4 seconds.
    TooShort,
    /// More than two channels.
    TooManyChannels,
}

impl Problem {
    /// Whether the track's file is read again when the window gets focus
    /// back, so restoring or fixing the file fixes its row. A file's length
    /// and channels don't change by themselves, so those aren't re-read.
    pub fn read_again_on_focus(self) -> bool {
        matches!(self, Problem::Missing | Problem::Unreadable)
    }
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

impl GapMode {
    /// The mode's name: "Gapless" or "2-second gaps". Readouts set it in
    /// capitals.
    pub fn name(self) -> &'static str {
        match self {
            GapMode::Gapless => "Gapless",
            GapMode::TwoSeconds => "2-second gaps",
        }
    }
}

/// Which way a move takes tracks: towards the start or the end of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// Why Move up or Move down is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveBlocked {
    NothingSelected,
    AtTop,
    AtBottom,
}

impl MoveBlocked {
    /// The reason written beside the disabled control. At either end of the
    /// list there is none: the list itself shows why.
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::NothingSelected => Some("Select tracks to move"),
            Self::AtTop | Self::AtBottom => None,
        }
    }
}

/// Why Track details is unavailable. Displays as the reason shown under the
/// disabled menu item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailsBlocked {
    /// No track is selected, or several are.
    NotOneSelected,
    /// The track's tags aren't known yet.
    Reading,
}

impl std::fmt::Display for DetailsBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotOneSelected => "Select one track to edit",
            Self::Reading => "Still reading this track",
        })
    }
}

/// An ordered list of tracks, a gap mode, and an optional Album title and
/// Album artist.
#[derive(Clone, Debug, Default)]
pub struct Project {
    tracks: Vec<Track>,
    next_id: u64,
    gap_mode: GapMode,
    album_title: Option<AlbumTitle>,
    album_artist: Option<Artist>,
    changed: bool,
}

impl Project {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The track `id`, if it's still in the project.
    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id() == id)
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

    /// None for a new project.
    pub fn album_title(&self) -> Option<&AlbumTitle> {
        self.album_title.as_ref()
    }

    /// Changes the Album title, marking the project changed if it differs.
    pub fn set_album_title(&mut self, title: Option<AlbumTitle>) {
        if self.album_title != title {
            self.album_title = title;
            self.changed = true;
        }
    }

    /// None for a new project.
    pub fn album_artist(&self) -> Option<&Artist> {
        self.album_artist.as_ref()
    }

    /// Changes the Album artist, marking the project changed if it differs.
    pub fn set_album_artist(&mut self, artist: Option<Artist>) {
        if self.album_artist != artist {
            self.album_artist = artist;
            self.changed = true;
        }
    }

    /// A track's Track artist: its [own](Track::own_artist), else the Album
    /// artist. A track may have none.
    pub fn track_artist<'a>(&'a self, track: &'a Track) -> Option<&'a str> {
        track
            .own_artist()
            .or_else(|| self.album_artist().map(Artist::as_str))
    }

    /// Whether there is CD-Text to write: an Album title, an Album artist,
    /// or any track with a typed or tagged title or artist. File names alone
    /// don't cause it.
    pub fn has_cd_text(&self) -> bool {
        self.has_cd_text_where(Track::has_own_text)
    }

    /// [`has_cd_text`](Self::has_cd_text), were track `id` to have a title
    /// or artist of its own, or neither, as `own_text` says.
    pub fn has_cd_text_if(&self, id: TrackId, own_text: bool) -> bool {
        self.has_cd_text_where(|track| {
            if track.id == id {
                own_text
            } else {
                track.has_own_text()
            }
        })
    }

    fn has_cd_text_where(&self, has_own_text: impl Fn(&Track) -> bool) -> bool {
        self.album_title.is_some()
            || self.album_artist.is_some()
            || self.tracks.iter().any(has_own_text)
    }

    /// Changes a track's typed title, marking the project changed if it
    /// differs. `None` goes back to the tag title or the file's name.
    pub fn set_track_title(&mut self, id: TrackId, title: Option<TrackTitle>) {
        if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id)
            && track.typed_title != title
        {
            track.typed_title = title;
            self.changed = true;
        }
    }

    /// Changes a track's typed artist, marking the project changed if it
    /// differs. `None` goes back to the tag artist or the Album artist.
    pub fn set_track_artist(&mut self, id: TrackId, artist: Option<Artist>) {
        if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id)
            && track.typed_artist != artist
        {
            track.typed_artist = artist;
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
        self.add_in_order(paths)
    }

    /// Appends files to the end as new tracks in the order given.
    fn add_in_order(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Vec<TrackId> {
        let mut ids = Vec::new();
        for path in paths {
            let id = TrackId(self.next_id);
            self.next_id += 1;
            self.tracks.push(Track {
                id,
                path,
                read_state: ReadState::Reading,
                typed_title: None,
                typed_artist: None,
            });
            ids.push(id);
        }
        self.changed |= !ids.is_empty();
        ids
    }

    /// Records that the project now matches its saved file.
    pub fn mark_saved(&mut self) {
        self.changed = false;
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
        self.changed |= moved;
        moved
    }

    /// Moves the `dragged` tracks, as one block in their list order, to the
    /// drop line at `gap`: the gap before row `gap` of the current list
    /// (`tracks().len()` is the end). Returns false if the order didn't
    /// change.
    pub fn move_to(&mut self, dragged: &[TrackId], gap: usize) -> bool {
        let before: Vec<TrackId> = self.tracks.iter().map(|t| t.id).collect();
        // Where the block goes among the tracks that stay: after every
        // staying track above the drop line.
        let at = self.tracks[..gap.min(self.tracks.len())]
            .iter()
            .filter(|t| !dragged.contains(&t.id))
            .count();
        let (block, mut staying): (Vec<Track>, Vec<Track>) = std::mem::take(&mut self.tracks)
            .into_iter()
            .partition(|t| dragged.contains(&t.id));
        staying.splice(at..at, block);
        self.tracks = staying;
        let moved = self.tracks.iter().map(|t| t.id).ne(before);
        self.changed |= moved;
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

    /// Why the `selected` tracks' title and artist can't be edited, if they
    /// can't: one track at a time, once it has been read. An error row can.
    pub fn details_blocked(&self, selected: &[TrackId]) -> Option<DetailsBlocked> {
        let mut tracks = self.tracks.iter().filter(|t| selected.contains(&t.id));
        match (tracks.next(), tracks.next()) {
            (Some(track), None) => {
                matches!(track.read_state, ReadState::Reading).then_some(DetailsBlocked::Reading)
            }
            _ => Some(DetailsBlocked::NotOneSelected),
        }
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
        self.changed = true;
        Some(first)
    }

    fn selected_flags(&self, selected: &[TrackId]) -> Vec<bool> {
        self.tracks
            .iter()
            .map(|track| selected.contains(&track.id))
            .collect()
    }

    /// The error alert shown while any track can't be burned.
    pub fn problem_alert(&self) -> Option<String> {
        match self.tracks.iter().filter(|t| t.problem().is_some()).count() {
            0 => None,
            1 => Some("1 track can't be burned. Remove it, or fix its file.".to_owned()),
            n => Some(format!(
                "{n} tracks can't be burned. Remove them, or fix their files."
            )),
        }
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

    #[test]
    fn a_title_from_the_files_name_has_no_extension_on_the_disc() {
        let mut project = Project::new();
        project.add(["D:/Mix/03 denim heart.v2.flac", "D:/Mix/untitled"].map(PathBuf::from));
        let titles: Vec<&str> = project.tracks().iter().map(Track::disc_title).collect();
        assert_eq!(titles, ["03 denim heart.v2", "untitled"]);

        let id = project.tracks()[0].id();
        project.set_read_state(id, tagged("Closer.flac", ""));
        assert_eq!(project.tracks()[0].disc_title(), "Closer.flac", "a tag");
        project.set_track_title(id, track_title("04 Closer.wav"));
        assert_eq!(project.tracks()[0].disc_title(), "04 Closer.wav", "typed");
    }

    #[test]
    fn a_track_is_found_by_its_id_until_its_removed() {
        let mut project = Project::new();
        let ids = project.add(["D:/1.wav", "D:/2.wav"].map(PathBuf::from));
        assert_eq!(project.track(ids[1]).map(Track::file_name), Some("2.wav"));
        project.remove(&ids[1..]);
        assert!(project.track(ids[1]).is_none());
    }

    #[test]
    fn a_track_may_decide_whether_there_is_cd_text() {
        let mut project = Project::new();
        let ids = project.add(["1.wav", "2.wav"].map(PathBuf::from));
        assert!(!project.has_cd_text());
        assert!(project.has_cd_text_if(ids[0], true));

        project.set_track_artist(ids[0], artist("Mia"));
        assert!(project.has_cd_text());
        assert!(!project.has_cd_text_if(ids[0], false));
        assert!(project.has_cd_text_if(ids[1], false), "the other's artist");

        project.set_track_artist(ids[0], None);
        project.set_album_title(title("Road Trip"));
        assert!(project.has_cd_text_if(ids[0], false), "the Album title");
    }

    #[test]
    fn track_details_need_one_track_that_has_been_read() {
        let mut project = Project::new();
        let ids = project.add(["D:/1.wav", "D:/2.wav"].map(PathBuf::from));
        project.set_read_state(ids[1], ReadState::Error(ReadError::Missing));
        let reason = |selected: &[TrackId]| {
            project
                .details_blocked(selected)
                .map(|reason| reason.to_string())
        };
        assert_eq!(reason(&[]).as_deref(), Some("Select one track to edit"));
        assert_eq!(reason(&ids).as_deref(), Some("Select one track to edit"));
        assert_eq!(
            reason(&ids[..1]).as_deref(),
            Some("Still reading this track")
        );
        assert_eq!(reason(&ids[1..]), None, "an error row can be edited");
    }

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
            artist: None,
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
    fn only_a_move_with_nothing_selected_has_a_written_reason() {
        assert_eq!(
            MoveBlocked::NothingSelected.reason(),
            Some("Select tracks to move")
        );
        assert_eq!(MoveBlocked::AtTop.reason(), None);
        assert_eq!(MoveBlocked::AtBottom.reason(), None);
    }

    fn read_as(state: ReadState) -> Track {
        let (mut project, id) = one_track(r"D:\Music\Summer\04 x.flac");
        project.set_read_state(id, state);
        project.tracks()[0].clone()
    }

    fn read_with(frames: u64, sample_rate: u32, channels: u16) -> Track {
        read_as(ReadState::Ready(TrackInfo {
            title: Some("x".to_owned()),
            artist: None,
            length: Length::new(frames, sample_rate),
            channels,
        }))
    }

    #[test]
    fn a_missing_file_is_a_problem_naming_the_path_it_looked_for() {
        let track = read_as(ReadState::Error(ReadError::Missing));
        assert_eq!(track.problem(), Some(Problem::Missing));
        assert_eq!(
            track.problem_text().as_deref(),
            Some(r"File not found · D:\Music\Summer\04 x.flac")
        );
        assert_eq!(track.length_text(), "--:--");
    }

    #[test]
    fn a_file_that_cant_be_read_is_a_problem() {
        let track = read_as(ReadState::Error(ReadError::Unreadable));
        assert_eq!(track.problem(), Some(Problem::Unreadable));
        assert_eq!(
            track.problem_text().as_deref(),
            Some("Can't read this file")
        );
        assert_eq!(track.length_text(), "--:--");
    }

    #[test]
    fn a_track_under_four_seconds_is_too_short_and_still_shows_its_length() {
        let track = read_with(4 * 48_000 - 1, 48_000, 2);
        assert_eq!(track.problem(), Some(Problem::TooShort));
        assert_eq!(
            track.problem_text().as_deref(),
            Some("Shorter than 4 seconds, too short to burn")
        );
        assert_eq!(track.length_text(), "00:03");
        assert_eq!(read_with(4 * 48_000, 48_000, 2).problem(), None);
    }

    #[test]
    fn more_than_two_channels_is_a_problem_and_still_shows_its_length() {
        let track = read_with(200 * 44_100, 44_100, 6);
        assert_eq!(track.problem(), Some(Problem::TooManyChannels));
        assert_eq!(
            track.problem_text().as_deref(),
            Some("5.1 audio isn't supported, only mono and stereo")
        );
        assert_eq!(track.length_text(), "03:20");
        assert_eq!(read_with(200 * 44_100, 44_100, 1).problem(), None);
        assert_eq!(
            read_with(200 * 44_100, 44_100, 3).problem(),
            Some(Problem::TooManyChannels)
        );
    }

    #[test]
    fn reading_and_good_tracks_have_no_problem() {
        assert_eq!(read_as(ReadState::Reading).problem(), None);
        assert_eq!(read_with(200 * 44_100, 44_100, 2).problem(), None);
        assert_eq!(read_with(200 * 44_100, 44_100, 2).problem_text(), None);
    }

    #[test]
    fn only_missing_and_unreadable_files_are_read_again() {
        assert!(Problem::Missing.read_again_on_focus());
        assert!(Problem::Unreadable.read_again_on_focus());
        assert!(!Problem::TooShort.read_again_on_focus());
        assert!(!Problem::TooManyChannels.read_again_on_focus());
    }

    #[test]
    fn the_error_alert_counts_the_tracks_that_cant_be_burned() {
        let mut project = Project::new();
        assert_eq!(project.problem_alert(), None);
        let ids = project.add(["a", "b", "c"].map(PathBuf::from));
        project.set_read_state(ids[0], ReadState::Error(ReadError::Missing));
        assert_eq!(
            project.problem_alert().as_deref(),
            Some("1 track can't be burned. Remove it, or fix its file.")
        );
        project.set_read_state(ids[2], ReadState::Error(ReadError::Unreadable));
        assert_eq!(
            project.problem_alert().as_deref(),
            Some("2 tracks can't be burned. Remove them, or fix their files.")
        );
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
    fn moving_or_removing_tracks_marks_the_project_changed() {
        let mut project = Project::new();
        let ids = project.add(["a.wav", "b.wav"].map(PathBuf::from));
        project.mark_saved();
        assert!(!project.move_tracks(&ids[..1], Direction::Up));
        assert!(
            !project.is_changed(),
            "a move that does nothing is no change"
        );
        assert!(project.move_tracks(&ids[1..], Direction::Up));
        assert!(project.is_changed());

        let mut project = Project::new();
        let ids = project.add(["a.wav"].map(PathBuf::from));
        project.mark_saved();
        project.remove(&ids);
        assert!(project.is_changed());
    }

    #[test]
    fn adding_tracks_marks_the_project_changed_and_saving_clears_it() {
        let mut project = Project::new();
        project.add(Vec::new());
        assert!(!project.is_changed(), "adding nothing is no change");
        project.add(["a.wav"].map(PathBuf::from));
        assert!(project.is_changed());
        project.mark_saved();
        assert!(!project.is_changed());
    }

    #[test]
    fn dragged_tracks_land_as_one_block_at_the_drop_line_in_their_order() {
        // The drop line sits before row 5 (gap 4): 6 and 2 land there, as
        // 2 then 6, the order they had.
        let (mut project, dragged) = numbered(7, &[6, 2]);
        project.mark_saved();
        assert!(project.move_to(&dragged, 4));
        assert_eq!(paths(&project), ["1", "3", "4", "2", "6", "5", "7"]);
        assert!(project.is_changed());
    }

    #[test]
    fn dragging_to_the_top_or_the_end() {
        let (mut project, dragged) = numbered(4, &[3]);
        assert!(project.move_to(&dragged, 0));
        assert_eq!(paths(&project), ["3", "1", "2", "4"]);

        let (mut project, dragged) = numbered(4, &[1, 3]);
        assert!(project.move_to(&dragged, 4));
        assert_eq!(paths(&project), ["2", "4", "1", "3"]);
    }

    #[test]
    fn dropping_a_track_next_to_itself_changes_nothing() {
        let (mut project, dragged) = numbered(3, &[2]);
        project.mark_saved();
        assert!(!project.move_to(&dragged, 1));
        assert!(!project.move_to(&dragged, 2));
        assert_eq!(paths(&project), ["1", "2", "3"]);
        assert!(!project.is_changed());
    }

    #[test]
    fn dropping_a_scattered_selection_inside_itself_gathers_it() {
        let (mut project, dragged) = numbered(5, &[1, 3, 5]);
        assert!(project.move_to(&dragged, 3));
        assert_eq!(paths(&project), ["2", "1", "3", "5", "4"]);
    }

    #[test]
    fn choosing_the_gap_mode_it_already_has_is_not_a_change() {
        let mut project = Project::new();
        project.set_gap_mode(GapMode::Gapless);
        assert!(!project.is_changed());
    }

    fn title(text: &str) -> Option<AlbumTitle> {
        AlbumTitle::parse(text).unwrap()
    }

    #[test]
    fn a_new_project_has_no_album_title() {
        assert_eq!(Project::new().album_title(), None);
    }

    #[test]
    fn changing_the_album_title_marks_the_project_changed_only_when_it_differs() {
        let mut project = Project::new();
        project.set_album_title(None);
        assert!(!project.is_changed(), "still no title");

        project.set_album_title(title("Road Trip '26"));
        assert_eq!(project.album_title(), title("Road Trip '26").as_ref());
        assert!(project.is_changed());

        project.mark_saved();
        project.set_album_title(title(" Road Trip '26 "));
        assert!(!project.is_changed(), "the same title, once trimmed");

        project.set_album_title(None);
        assert_eq!(project.album_title(), None);
        assert!(project.is_changed());
    }

    fn track_title(text: &str) -> Option<TrackTitle> {
        TrackTitle::parse(text).unwrap()
    }

    fn artist(text: &str) -> Option<Artist> {
        Artist::parse(text).unwrap()
    }

    fn tagged(title: &str, artist: &str) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: Some(title.to_owned()),
            artist: Some(artist.to_owned()),
            length: Length::new(44_100, 44_100),
            channels: 2,
        })
    }

    #[test]
    fn the_track_title_is_the_typed_one_then_the_tags_then_the_files_name() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        assert_eq!(project.tracks()[0].title(), "04 Closer.flac");
        assert_eq!(project.tracks()[0].disc_title(), "04 Closer");

        project.set_read_state(id, tagged("Closer", "Polaroid Sun"));
        assert_eq!(project.tracks()[0].title(), "Closer");

        project.set_track_title(id, track_title("Closer (live)"));
        let track = &project.tracks()[0];
        assert_eq!(track.title(), "Closer (live)");
        assert_eq!(track.tag_title(), Some("Closer"), "still known");
        assert_eq!(track.typed_title(), track_title("Closer (live)").as_ref());

        project.set_track_title(id, None);
        assert_eq!(project.tracks()[0].title(), "Closer");

        project.set_read_state(id, ready(None, 1, 1));
        project.set_track_title(id, track_title("04 Closer.flac"));
        assert_eq!(
            project.tracks()[0].disc_title(),
            "04 Closer.flac",
            "typed, even if it reads the same"
        );
    }

    #[test]
    fn the_track_artist_is_the_typed_one_then_the_tags_then_the_album_artist() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        let shown = |project: &Project| {
            project
                .track_artist(&project.tracks()[0])
                .map(str::to_owned)
        };
        assert_eq!(shown(&project), None);

        project.set_album_artist(artist("Various"));
        assert_eq!(shown(&project).as_deref(), Some("Various"));
        assert_eq!(project.tracks()[0].own_artist(), None);

        project.set_read_state(id, tagged("Closer", "  "));
        assert_eq!(shown(&project).as_deref(), Some("Various"), "a blank tag");

        project.set_read_state(id, tagged("Closer", "Polaroid Sun"));
        assert_eq!(shown(&project).as_deref(), Some("Polaroid Sun"));

        project.set_track_artist(id, artist("Vector Bloom"));
        let track = &project.tracks()[0];
        assert_eq!(shown(&project).as_deref(), Some("Vector Bloom"));
        assert_eq!(track.own_artist(), Some("Vector Bloom"));
        assert_eq!(track.tag_artist(), Some("Polaroid Sun"), "still known");
        assert_eq!(track.typed_artist(), artist("Vector Bloom").as_ref());

        project.set_track_artist(id, None);
        assert_eq!(shown(&project).as_deref(), Some("Polaroid Sun"));
    }

    #[test]
    fn two_tracks_of_the_same_file_have_their_own_typed_text() {
        let mut project = Project::new();
        let ids = project.add(["a.wav", "a.wav"].map(PathBuf::from));
        project.set_track_title(ids[1], track_title("Reprise"));
        project.set_track_artist(ids[1], artist("Vector Bloom"));
        assert_eq!(project.tracks()[0].title(), "a.wav");
        assert_eq!(project.tracks()[0].own_artist(), None);
        assert_eq!(project.tracks()[1].title(), "Reprise");
    }

    #[test]
    fn typed_text_outlasts_every_read_of_the_file() {
        let (mut project, id) = one_track("D:/Music/04 Closer.flac");
        project.set_track_title(id, track_title("Denim Heart"));
        project.set_track_artist(id, artist("Vector Bloom"));
        for state in [
            ReadState::Error(ReadError::Missing),
            ReadState::Reading,
            tagged("Closer", "Polaroid Sun"),
        ] {
            project.set_read_state(id, state);
            assert_eq!(project.tracks()[0].title(), "Denim Heart");
            assert_eq!(project.tracks()[0].own_artist(), Some("Vector Bloom"));
        }
    }

    #[test]
    fn typed_text_and_the_album_artist_mark_the_project_changed_only_when_they_differ() {
        let (mut project, id) = one_track("a.wav");
        project.mark_saved();
        project.set_album_artist(None);
        project.set_track_title(id, None);
        project.set_track_artist(id, None);
        assert!(!project.is_changed(), "still none");

        let edits: [fn(&mut Project, TrackId); 3] = [
            |project, _| project.set_album_artist(artist("Various")),
            |project, id| project.set_track_title(id, track_title("Denim Heart")),
            |project, id| project.set_track_artist(id, artist("Vector Bloom")),
        ];
        for edit in edits {
            edit(&mut project, id);
            assert!(project.is_changed());
            project.mark_saved();
            edit(&mut project, id);
            assert!(!project.is_changed(), "the same text again");
        }
        assert_eq!(project.album_artist(), artist("Various").as_ref());
    }
}
