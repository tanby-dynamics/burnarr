//! The `.burn` file: a project saved as versioned, pretty-printed JSON.
//!
//! A track stores only its path. In memory tracks hold absolute paths; the
//! file holds them relative to itself (`..` allowed) when they're on the
//! same volume, absolute otherwise, always with forward slashes. Titles and
//! lengths aren't stored: they're read again from the audio on every open.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{GapMode, Project};

/// The extension every project file has.
pub const EXTENSION: &str = "burn";

/// The `format` every project file names.
const FORMAT: &str = "burnarr-project";
/// The version this Burnarr writes, and the newest it can open.
const VERSION: u64 = 1;

/// Why a file couldn't be opened as a project. Displays as the message the
/// user sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// Saved by a later Burnarr, in a version this one can't read.
    Newer,
    /// Not a Burnarr project, or damaged.
    NotAProject,
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Newer => "This project was saved by a newer Burnarr",
            Self::NotAProject => "This file isn't a Burnarr project",
        })
    }
}

impl std::error::Error for OpenError {}

/// `path` with the `.burn` extension: kept if it has it (in any case),
/// added otherwise ("mix.v2" becomes "mix.v2.burn").
pub fn with_extension(path: &Path) -> PathBuf {
    let has_it = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(EXTENSION));
    if has_it {
        return path.to_owned();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(EXTENSION);
    PathBuf::from(name)
}

/// The project's name: its file's name without `.burn`, or "Untitled"
/// before its first save.
pub fn project_name(file: Option<&Path>) -> String {
    file.and_then(|file| file.file_stem()).map_or_else(
        || "Untitled".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileV1<'a> {
    format: &'a str,
    version: u64,
    gap_mode: GapModeV1,
    tracks: Vec<TrackV1>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadV1 {
    gap_mode: GapModeV1,
    tracks: Vec<TrackV1>,
}

#[derive(Serialize, Deserialize)]
struct TrackV1 {
    path: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum GapModeV1 {
    Gapless,
    TwoSeconds,
}

impl From<GapMode> for GapModeV1 {
    fn from(mode: GapMode) -> Self {
        match mode {
            GapMode::Gapless => Self::Gapless,
            GapMode::TwoSeconds => Self::TwoSeconds,
        }
    }
}

impl From<GapModeV1> for GapMode {
    fn from(mode: GapModeV1) -> Self {
        match mode {
            GapModeV1::Gapless => Self::Gapless,
            GapModeV1::TwoSeconds => Self::TwoSeconds,
        }
    }
}

impl Project {
    /// The project as the text of a `.burn` file saved at `file` (an
    /// absolute path). Track paths are made relative to `file` here, so
    /// saving somewhere else gives paths that work from there.
    pub fn to_burn(&self, file: &Path) -> String {
        let folder = file.parent().unwrap_or(Path::new(""));
        let saved = FileV1 {
            format: FORMAT,
            version: VERSION,
            gap_mode: self.gap_mode().into(),
            tracks: self
                .tracks()
                .iter()
                .map(|track| TrackV1 {
                    path: stored_path(track.path(), folder),
                })
                .collect(),
        };
        let mut text = serde_json::to_string_pretty(&saved).expect("a project always serialises");
        text.push('\n');
        text
    }

    /// Reads a project from the text of the `.burn` file at `file` (an
    /// absolute path). Its tracks are all [`Reading`](crate::ReadState),
    /// to be read again from their files, and the project is unchanged.
    pub fn from_burn(text: &str, file: &Path) -> Result<Project, OpenError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| OpenError::NotAProject)?;
        if value.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
            return Err(OpenError::NotAProject);
        }
        let version = value
            .get("version")
            .and_then(|v| v.as_u64())
            .ok_or(OpenError::NotAProject)?;
        // Older versions are migrated here, one step at a time, as they
        // come to exist.
        let saved: ReadV1 = match version {
            VERSION => serde_json::from_value(value).map_err(|_| OpenError::NotAProject)?,
            newer if newer > VERSION => return Err(OpenError::Newer),
            _ => return Err(OpenError::NotAProject),
        };
        let folder = file.parent().unwrap_or(Path::new(""));
        let mut project = Project::new();
        project.add_in_order(saved.tracks.iter().map(|t| resolve(&t.path, folder)));
        project.set_gap_mode(saved.gap_mode.into());
        project.mark_saved();
        Ok(project)
    }
}

/// How `track` is written in a file in `folder`: relative with `..` when
/// they share a volume, absolute otherwise; forward slashes either way.
fn stored_path(track: &Path, folder: &Path) -> String {
    match relative_to(track, folder) {
        Some(parts) => parts.join("/"),
        None => track.to_string_lossy().replace('\\', "/"),
    }
}

/// The components leading from `folder` to `track`, or `None` when they
/// aren't on the same volume.
fn relative_to(track: &Path, folder: &Path) -> Option<Vec<String>> {
    let (track, folder) = (normalise(track), normalise(folder));
    let track: Vec<Component> = track.components().collect();
    let folder: Vec<Component> = folder.components().collect();
    let same_volume = |n: usize| {
        track.len() >= n
            && folder.len() >= n
            && track[..n]
                .iter()
                .zip(&folder[..n])
                .all(|(a, b)| same_component(a, b))
    };
    // Both must be absolute and start at the same prefix (Windows) and root.
    let roots = track
        .iter()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .count();
    if roots == 0 || !same_volume(roots) {
        return None;
    }
    let common = track
        .iter()
        .zip(&folder)
        .take_while(|(a, b)| same_component(a, b))
        .count();
    let ups = folder.len() - common;
    let parts = std::iter::repeat_n("..".to_owned(), ups)
        .chain(
            track[common..]
                .iter()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()),
        )
        .collect();
    Some(parts)
}

/// Windows paths ignore case; elsewhere they don't.
fn same_component(a: &Component, b: &Component) -> bool {
    if cfg!(windows) {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    } else {
        a == b
    }
}

/// The absolute path a stored path means for a file in `folder`.
fn resolve(stored: &str, folder: &Path) -> PathBuf {
    let path = Path::new(stored);
    if path.is_absolute() {
        normalise(path)
    } else {
        normalise(&folder.join(path))
    }
}

/// `path` with `.` and `..` worked out, in the platform's separators.
fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let at_root = matches!(
                    out.components().next_back(),
                    None | Some(Component::Prefix(_) | Component::RootDir)
                );
                if at_root {
                    if !out.has_root() {
                        out.push("..");
                    }
                } else {
                    out.pop();
                }
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReadState;

    fn project(paths: &[&str], gap_mode: GapMode) -> Project {
        let mut project = Project::new();
        project.add_in_order(paths.iter().map(PathBuf::from));
        project.set_gap_mode(gap_mode);
        project
    }

    fn stored(text: &str) -> Vec<String> {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        value["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["path"].as_str().unwrap().to_owned())
            .collect()
    }

    fn paths(project: &Project) -> Vec<PathBuf> {
        project
            .tracks()
            .iter()
            .map(|t| t.path().to_owned())
            .collect()
    }

    #[cfg(windows)]
    #[test]
    fn the_file_is_versioned_pretty_json_with_a_path_per_track_and_the_gap_mode() {
        let project = project(
            &[
                r"D:\Music\Projects\Summer\01 Opening.flac",
                r"D:\Music\Shared\02 Interlude.wav",
                r"E:\Music\03 Closer.mp3",
            ],
            GapMode::Gapless,
        );

        let text = project.to_burn(Path::new(r"D:\Music\Projects\Summer mix.burn"));

        assert_eq!(
            text,
            r#"{
  "format": "burnarr-project",
  "version": 1,
  "gapMode": "gapless",
  "tracks": [
    {
      "path": "Summer/01 Opening.flac"
    },
    {
      "path": "../Shared/02 Interlude.wav"
    },
    {
      "path": "E:/Music/03 Closer.mp3"
    }
  ]
}
"#
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_saved_project_opens_with_the_same_tracks_and_gap_mode_to_be_read_again() {
        let file = Path::new(r"D:\Music\Projects\Summer mix.burn");
        let tracks = [
            r"D:\Music\Projects\Summer\01 Opening.flac",
            r"D:\Music\Shared\02 Interlude.wav",
            r"E:\Music\03 Closer.mp3",
            r"D:\Music\Shared\02 Interlude.wav",
        ];
        let saved = project(&tracks, GapMode::TwoSeconds);

        let opened = Project::from_burn(&saved.to_burn(file), file).unwrap();

        assert_eq!(paths(&opened), tracks.map(PathBuf::from));
        assert_eq!(opened.gap_mode(), GapMode::TwoSeconds);
        assert!(
            opened
                .tracks()
                .iter()
                .all(|t| t.read_state() == &ReadState::Reading)
        );
        assert!(!opened.is_changed());
    }

    #[cfg(windows)]
    #[test]
    fn save_as_to_another_folder_recomputes_the_relative_paths() {
        let project = project(&[r"D:\Music\Summer\01 a.flac"], GapMode::Gapless);
        assert_eq!(
            stored(&project.to_burn(Path::new(r"D:\Music\mix.burn"))),
            ["Summer/01 a.flac"]
        );
        assert_eq!(
            stored(&project.to_burn(Path::new(r"D:\Projects\2026\mix.burn"))),
            ["../../Music/Summer/01 a.flac"]
        );
        assert_eq!(
            stored(&project.to_burn(Path::new(r"C:\Users\me\mix.burn"))),
            ["D:/Music/Summer/01 a.flac"],
            "another volume is absolute"
        );
    }

    #[cfg(windows)]
    #[test]
    fn drive_letters_and_folders_match_whatever_their_case() {
        let project = project(&[r"d:\music\Summer\a.flac"], GapMode::Gapless);
        assert_eq!(
            stored(&project.to_burn(Path::new(r"D:\Music\mix.burn"))),
            ["Summer/a.flac"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn network_shares_are_relative_only_within_the_same_share() {
        let project = project(&[r"\\nas\music\Summer\a.flac"], GapMode::Gapless);
        assert_eq!(
            stored(&project.to_burn(Path::new(r"\\nas\music\mix.burn"))),
            ["Summer/a.flac"]
        );
        assert_eq!(
            stored(&project.to_burn(Path::new(r"\\nas\other\mix.burn"))),
            ["//nas/music/Summer/a.flac"]
        );
        let reopened = Project::from_burn(
            &project.to_burn(Path::new(r"D:\mix.burn")),
            Path::new(r"D:\mix.burn"),
        )
        .unwrap();
        assert_eq!(
            paths(&reopened),
            [PathBuf::from(r"\\nas\music\Summer\a.flac")]
        );
    }

    #[cfg(windows)]
    #[test]
    fn opening_resolves_paths_against_the_files_folder() {
        let text = r#"{
            "format": "burnarr-project", "version": 1, "gapMode": "twoSeconds",
            "tracks": [
                { "path": "Summer/./01 a.flac" },
                { "path": "../Shared/02 b.wav" },
                { "path": "E:/Music/03 c.mp3" }
            ]
        }"#;

        let opened = Project::from_burn(text, Path::new(r"D:\Music\Projects\mix.burn")).unwrap();

        assert_eq!(
            paths(&opened),
            [
                r"D:\Music\Projects\Summer\01 a.flac",
                r"D:\Music\Shared\02 b.wav",
                r"E:\Music\03 c.mp3",
            ]
            .map(PathBuf::from)
        );
        assert_eq!(opened.gap_mode(), GapMode::TwoSeconds);
    }

    #[test]
    fn a_newer_version_is_refused() {
        let text = r#"{ "format": "burnarr-project", "version": 2, "somethingNew": [] }"#;
        let error = Project::from_burn(text, Path::new("mix.burn")).unwrap_err();
        assert_eq!(error, OpenError::Newer);
        assert_eq!(
            error.to_string(),
            "This project was saved by a newer Burnarr"
        );
    }

    #[test]
    fn a_file_that_isnt_a_project_is_refused() {
        for text in [
            "",
            "not json",
            r#"{ "version": 1, "gapMode": "gapless", "tracks": [] }"#,
            r#"{ "format": "something-else", "version": 1, "gapMode": "gapless", "tracks": [] }"#,
            r#"{ "format": "burnarr-project", "gapMode": "gapless", "tracks": [] }"#,
            r#"{ "format": "burnarr-project", "version": 0, "gapMode": "gapless", "tracks": [] }"#,
            r#"{ "format": "burnarr-project", "version": 1, "gapMode": "loud", "tracks": [] }"#,
            r#"{ "format": "burnarr-project", "version": 1, "gapMode": "gapless" }"#,
        ] {
            assert_eq!(
                Project::from_burn(text, Path::new("mix.burn")).unwrap_err(),
                OpenError::NotAProject,
                "{text}"
            );
        }
        assert_eq!(
            OpenError::NotAProject.to_string(),
            "This file isn't a Burnarr project"
        );
    }

    #[test]
    fn save_as_always_ends_in_burn() {
        assert_eq!(with_extension(Path::new("mix")), Path::new("mix.burn"));
        assert_eq!(with_extension(Path::new("mix.burn")), Path::new("mix.burn"));
        assert_eq!(with_extension(Path::new("mix.BURN")), Path::new("mix.BURN"));
        assert_eq!(
            with_extension(Path::new("Summer mix.v2")),
            Path::new("Summer mix.v2.burn")
        );
    }

    #[test]
    fn the_name_is_the_files_name_without_burn_or_untitled() {
        assert_eq!(project_name(None), "Untitled");
        assert_eq!(
            project_name(Some(Path::new("D:/Music/Summer mix.burn"))),
            "Summer mix"
        );
    }
}
