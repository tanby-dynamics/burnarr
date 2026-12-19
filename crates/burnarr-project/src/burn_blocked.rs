//! Why Burn is unavailable: one reason at a time, the first that applies.
//! Shared by the Burn button, the Disc menu and Ctrl+B.

use crate::{Problem, Project, layout};

/// The most tracks an audio CD holds.
pub const MAX_TRACKS: usize = 99;

/// Why Burn is unavailable. Displays as the reason written beside the
/// disabled Burn button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BurnBlocked {
    /// No tracks.
    Empty,
    /// Some track's length isn't known yet.
    Reading,
    /// Some tracks can't be burned. `problem` is set when they all have the
    /// same one; `first` is the 1-based number of the first of them.
    Problems {
        count: usize,
        problem: Option<Problem>,
        first: usize,
    },
    /// More tracks than a CD holds, by `over`.
    TooManyTracks { over: usize },
    /// The tracks don't fit an 80-minute CD-R, by `over_by` (`mm:ss`).
    OverCapacity { over_by: String },
}

impl Project {
    /// Why Burn is unavailable, if it is: empty, still reading, error rows,
    /// over 99 tracks, then over capacity, the first that applies.
    pub fn burn_blocked(&self) -> Option<BurnBlocked> {
        let tracks = self.tracks();
        if tracks.is_empty() {
            return Some(BurnBlocked::Empty);
        }
        if tracks
            .iter()
            .any(|t| t.length().is_none() && t.problem().is_none())
        {
            return Some(BurnBlocked::Reading);
        }
        let mut problems = tracks
            .iter()
            .enumerate()
            .filter_map(|(ix, t)| t.problem().map(|p| (ix + 1, p)));
        if let Some((first, problem)) = problems.next() {
            let mut count = 1;
            let mut shared = Some(problem);
            for (_, other) in problems {
                count += 1;
                if shared != Some(other) {
                    shared = None;
                }
            }
            return Some(BurnBlocked::Problems {
                count,
                problem: shared,
                first,
            });
        }
        if tracks.len() > MAX_TRACKS {
            return Some(BurnBlocked::TooManyTracks {
                over: tracks.len() - MAX_TRACKS,
            });
        }
        layout(self)
            .capacity()
            .over_by_text()
            .map(|over_by| BurnBlocked::OverCapacity { over_by })
    }
}

impl std::fmt::Display for BurnBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("Add tracks to burn"),
            Self::Reading => f.write_str("Reading track lengths…"),
            Self::Problems {
                count: 1,
                problem: Some(problem),
                first,
            } => write!(f, "Track {first} {}", one_track(*problem)),
            Self::Problems {
                count,
                problem: Some(problem),
                ..
            } => write!(f, "{count} tracks {}", many_tracks(*problem)),
            Self::Problems { count, .. } => write!(
                f,
                "{count} tracks can't be burned, remove them or fix their files"
            ),
            Self::TooManyTracks { over: 1 } => {
                f.write_str("Over the 99-track limit, remove 1 track")
            }
            Self::TooManyTracks { over } => {
                write!(f, "Over the 99-track limit, remove {over} tracks")
            }
            Self::OverCapacity { over_by } => write!(f, "Over by {over_by}, remove tracks to fit"),
        }
    }
}

fn one_track(problem: Problem) -> &'static str {
    match problem {
        Problem::Missing => "is missing, remove or restore it",
        Problem::Unreadable => "can't be read, remove it or fix its file",
        Problem::TooShort => "is too short to burn, remove it",
        Problem::TooManyChannels => "is 5.1 audio, remove it",
    }
}

fn many_tracks(problem: Problem) -> &'static str {
    match problem {
        Problem::Missing => "are missing, remove or restore them",
        Problem::Unreadable => "can't be read, remove them or fix their files",
        Problem::TooShort => "are too short to burn, remove them",
        Problem::TooManyChannels => "are 5.1 audio, remove them",
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{Length, ReadError, ReadState, TrackInfo};

    use super::*;

    fn ready(seconds: u64, channels: u16) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: None,
            artist: None,
            length: Length::new(seconds * 44_100, 44_100),
            channels,
        })
    }

    const MISSING: ReadState = ReadState::Error(ReadError::Missing);

    /// A project with one track per state, in order.
    fn project(states: &[ReadState]) -> Project {
        let mut project = Project::new();
        let ids = project.add((0..states.len()).map(|i| PathBuf::from(format!("D:/{i:03}.flac"))));
        for (id, state) in ids.into_iter().zip(states) {
            project.set_read_state(id, state.clone());
        }
        project
    }

    fn reason(states: &[ReadState]) -> Option<String> {
        project(states).burn_blocked().map(|r| r.to_string())
    }

    #[test]
    fn a_project_of_readable_tracks_that_fit_can_burn() {
        assert_eq!(reason(&[ready(200, 2), ready(200, 1)]), None);
    }

    #[test]
    fn an_empty_project_says_to_add_tracks() {
        assert_eq!(reason(&[]).as_deref(), Some("Add tracks to burn"));
    }

    #[test]
    fn reading_comes_before_error_rows() {
        assert_eq!(
            reason(&[MISSING, ReadState::Reading, ready(3, 2)]).as_deref(),
            Some("Reading track lengths…")
        );
    }

    #[test]
    fn error_rows_that_share_a_problem_get_a_specific_reason() {
        assert_eq!(
            reason(&[ready(200, 2), MISSING, MISSING]).as_deref(),
            Some("2 tracks are missing, remove or restore them")
        );
        assert_eq!(
            reason(&[ready(200, 2), ready(200, 2), ready(3, 2)]).as_deref(),
            Some("Track 3 is too short to burn, remove it")
        );
        assert_eq!(
            reason(&[ready(200, 6)]).as_deref(),
            Some("Track 1 is 5.1 audio, remove it")
        );
        assert_eq!(
            reason(&[
                ReadState::Error(ReadError::Unreadable),
                ReadState::Error(ReadError::Unreadable)
            ])
            .as_deref(),
            Some("2 tracks can't be read, remove them or fix their files")
        );
    }

    #[test]
    fn error_rows_with_mixed_problems_get_the_general_reason() {
        assert_eq!(
            reason(&[MISSING, ready(3, 2), ready(200, 6)]).as_deref(),
            Some("3 tracks can't be burned, remove them or fix their files")
        );
    }

    #[test]
    fn error_rows_come_before_the_track_limit() {
        let mut states = vec![ready(5, 2); 100];
        states[50] = MISSING;
        assert_eq!(
            reason(&states).as_deref(),
            Some("Track 51 is missing, remove or restore it")
        );
    }

    #[test]
    fn over_99_tracks_says_how_many_to_remove() {
        assert_eq!(reason(&vec![ready(5, 2); 99]), None);
        assert_eq!(
            reason(&vec![ready(5, 2); 100]).as_deref(),
            Some("Over the 99-track limit, remove 1 track")
        );
        assert_eq!(
            reason(&vec![ready(5, 2); 102]).as_deref(),
            Some("Over the 99-track limit, remove 3 tracks")
        );
    }

    #[test]
    fn the_track_limit_comes_before_capacity() {
        // 100 tracks of 60 s: well over 80 minutes too.
        assert_eq!(
            reason(&vec![ready(60, 2); 100]).as_deref(),
            Some("Over the 99-track limit, remove 1 track")
        );
    }

    #[test]
    fn over_capacity_says_by_how_much() {
        // 84 minutes of audio and the 2-second pregap: 84:02 against 80:00.
        assert_eq!(
            reason(&[ready(42 * 60, 2), ready(42 * 60, 2)]).as_deref(),
            Some("Over by 04:02, remove tracks to fit")
        );
    }
}
