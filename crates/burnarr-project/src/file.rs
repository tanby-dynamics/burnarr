//! The `.burn` file: a project saved as versioned, pretty-printed JSON.
//!
//! A track stores its path and, from version 3, the title and artist the
//! user typed for it. In memory tracks hold absolute paths; the file holds
//! them relative to itself (`..` allowed) when they're on the same volume,
//! absolute otherwise, always with forward slashes. Text from tags and
//! lengths aren't stored: they're read again from the audio on every open.
//! The project's Album title is stored from version 2, its Album artist from
//! version 3.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AlbumTitle, Artist, GapMode, Project, TrackTitle, TypedTextError};

/// The extension every project file has.
pub const EXTENSION: &str = "burn";

/// The `format` every project file names.
const FORMAT: &str = "burnarr-project";
/// The version this Burnarr writes, and the newest it can open.
const VERSION: u64 = 3;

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

/// The project's name: its file's name without `.burn`. Before its first
/// save, its Album title, else "Untitled". The Album title never renames
/// a saved project.
pub fn project_name(file: Option<&Path>, album_title: Option<&AlbumTitle>) -> String {
    match (file.and_then(Path::file_stem), album_title) {
        (Some(stem), _) => stem.to_string_lossy().into_owned(),
        (None, Some(title)) => title.as_str().to_owned(),
        (None, None) => UNTITLED.to_owned(),
    }
}

/// The name of a project with neither a file nor an Album title.
const UNTITLED: &str = "Untitled";

/// The file name Save as suggests: the project's name with `.burn`. Before
/// the first save that's the Album title with the characters Windows
/// doesn't allow in file names removed (and the spaces left around them
/// closed up), or "Untitled.burn" if nothing is left.
pub fn suggested_file_name(file: Option<&Path>, album_title: Option<&AlbumTitle>) -> String {
    let name = match (file, album_title) {
        (None, Some(title)) => {
            let allowed: String = title
                .as_str()
                .chars()
                .filter(|&c| !is_disallowed_in_file_names(c))
                .collect();
            let name = allowed.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() {
                UNTITLED.to_owned()
            } else {
                name
            }
        }
        _ => project_name(file, album_title),
    };
    format!("{name}.{EXTENSION}")
}

/// Characters Windows refuses in a file name.
fn is_disallowed_in_file_names(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
}

/// Version 3: version 2, the Album artist, and each track's typed title and
/// artist, each left out when there is none.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileV3<'a> {
    format: &'a str,
    version: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_title: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_artist: Option<&'a str>,
    gap_mode: GapModeV1,
    tracks: Vec<TrackV3>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadV3 {
    #[serde(default)]
    album_title: Option<String>,
    #[serde(default)]
    album_artist: Option<String>,
    gap_mode: GapModeV1,
    tracks: Vec<TrackV3>,
}

#[derive(Serialize, Deserialize)]
struct TrackV3 {
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artist: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadV2 {
    #[serde(default)]
    album_title: Option<String>,
    gap_mode: GapModeV1,
    tracks: Vec<TrackV1>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadV1 {
    gap_mode: GapModeV1,
    tracks: Vec<TrackV1>,
}

impl From<ReadV1> for ReadV2 {
    /// Version 1 had no Album title.
    fn from(v1: ReadV1) -> Self {
        ReadV2 {
            album_title: None,
            gap_mode: v1.gap_mode,
            tracks: v1.tracks,
        }
    }
}

impl From<ReadV2> for ReadV3 {
    /// Version 2 had no artists and no typed track titles.
    fn from(v2: ReadV2) -> Self {
        ReadV3 {
            album_title: v2.album_title,
            album_artist: None,
            gap_mode: v2.gap_mode,
            tracks: v2
                .tracks
                .into_iter()
                .map(|track| TrackV3 {
                    path: track.path,
                    title: None,
                    artist: None,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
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
        let saved = FileV3 {
            format: FORMAT,
            version: VERSION,
            album_title: self.album_title().map(AlbumTitle::as_str),
            album_artist: self.album_artist().map(Artist::as_str),
            gap_mode: self.gap_mode().into(),
            tracks: self
                .tracks()
                .iter()
                .map(|track| TrackV3 {
                    path: stored_path(track.path(), folder),
                    title: track.typed_title().map(|title| title.as_str().to_owned()),
                    artist: track
                        .typed_artist()
                        .map(|artist| artist.as_str().to_owned()),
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
        // Older versions are migrated here, one step at a time.
        let saved: ReadV3 = match version {
            1 => ReadV2::from(read::<ReadV1>(value)?).into(),
            2 => read::<ReadV2>(value)?.into(),
            VERSION => read(value)?,
            newer if newer > VERSION => return Err(OpenError::Newer),
            _ => return Err(OpenError::NotAProject),
        };
        let folder = file.parent().unwrap_or(Path::new(""));
        let mut project = Project::new();
        let ids = project.add_in_order(saved.tracks.iter().map(|t| resolve(&t.path, folder)));
        for (id, track) in ids.into_iter().zip(saved.tracks) {
            project.set_track_title(id, typed(track.title, TrackTitle::parse)?);
            project.set_track_artist(id, typed(track.artist, Artist::parse)?);
        }
        project.set_gap_mode(saved.gap_mode.into());
        project.set_album_title(typed(saved.album_title, AlbumTitle::parse)?);
        project.set_album_artist(typed(saved.album_artist, Artist::parse)?);
        project.mark_saved();
        Ok(project)
    }
}

/// One version's fields, or why the file isn't a project.
fn read<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T, OpenError> {
    serde_json::from_value(value).map_err(|_| OpenError::NotAProject)
}

/// Stored typed text, checked with its `parse`. Text Burnarr would never have
/// saved means the file was damaged.
fn typed<T>(
    stored: Option<String>,
    parse: impl Fn(&str) -> Result<Option<T>, TypedTextError>,
) -> Result<Option<T>, OpenError> {
    match stored {
        Some(text) => parse(&text).map_err(|_| OpenError::NotAProject),
        None => Ok(None),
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
    use crate::{Artist, ReadState, TrackTitle};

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
  "version": 3,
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
    fn the_album_title_is_saved_after_the_version_and_opens_again() {
        let mut saved = project(&[], GapMode::TwoSeconds);
        saved.set_album_title(crate::AlbumTitle::parse("Road Trip '26").unwrap());
        let file = Path::new("mix.burn");

        let text = saved.to_burn(file);

        assert_eq!(
            text,
            r#"{
  "format": "burnarr-project",
  "version": 3,
  "albumTitle": "Road Trip '26",
  "gapMode": "twoSeconds",
  "tracks": []
}
"#
        );
        let opened = Project::from_burn(&text, file).unwrap();
        assert_eq!(
            opened.album_title().map(|t| t.as_str()),
            Some("Road Trip '26")
        );
        assert!(!opened.is_changed());
    }

    #[test]
    fn no_album_title_is_left_out_of_the_file() {
        let text = project(&[], GapMode::Gapless).to_burn(Path::new("mix.burn"));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], 3);
        assert!(value.get("albumTitle").is_none(), "{text}");
        let opened = Project::from_burn(&text, Path::new("mix.burn")).unwrap();
        assert_eq!(opened.album_title(), None);
    }

    #[test]
    fn a_version_1_file_opens_with_no_album_title() {
        let text = r#"{
            "format": "burnarr-project", "version": 1, "gapMode": "twoSeconds",
            "albumTitle": "Not in version 1",
            "tracks": [ { "path": "a.wav" } ]
        }"#;
        let opened = Project::from_burn(text, Path::new("mix.burn")).unwrap();
        assert_eq!(opened.album_title(), None);
        assert_eq!(opened.gap_mode(), GapMode::TwoSeconds);
        assert_eq!(opened.tracks().len(), 1);
        assert!(!opened.is_changed());
    }

    #[test]
    fn an_album_title_that_cant_be_one_is_a_damaged_file() {
        for title in [r#""★""#, &format!(r#""{}""#, "a".repeat(81)), "42"] {
            let text = format!(
                r#"{{ "format": "burnarr-project", "version": 2, "albumTitle": {title},
                    "gapMode": "gapless", "tracks": [] }}"#
            );
            assert_eq!(
                Project::from_burn(&text, Path::new("mix.burn")).unwrap_err(),
                OpenError::NotAProject,
                "{text}"
            );
        }
    }

    #[test]
    fn a_blank_album_title_in_the_file_is_no_title() {
        let text = r#"{ "format": "burnarr-project", "version": 2, "albumTitle": "  ",
            "gapMode": "gapless", "tracks": [] }"#;
        let opened = Project::from_burn(text, Path::new("mix.burn")).unwrap();
        assert_eq!(opened.album_title(), None);
    }

    #[test]
    fn the_album_artist_and_typed_text_are_saved_and_open_again() {
        let mut saved = project(&["a.wav", "a.wav", "b.wav"], GapMode::Gapless);
        saved.set_album_artist(Artist::parse("Various").unwrap());
        let ids: Vec<_> = saved.tracks().iter().map(|t| t.id()).collect();
        saved.set_track_title(ids[0], TrackTitle::parse("Denim Heart").unwrap());
        saved.set_track_artist(ids[0], Artist::parse("Polaroid Sun").unwrap());
        saved.set_track_artist(ids[2], Artist::parse("Sigur Rós").unwrap());
        let file = Path::new("mix.burn");

        let text = saved.to_burn(file);

        assert_eq!(
            text,
            r#"{
  "format": "burnarr-project",
  "version": 3,
  "albumArtist": "Various",
  "gapMode": "gapless",
  "tracks": [
    {
      "path": "a.wav",
      "title": "Denim Heart",
      "artist": "Polaroid Sun"
    },
    {
      "path": "a.wav"
    },
    {
      "path": "b.wav",
      "artist": "Sigur Rós"
    }
  ]
}
"#
        );
        let opened = Project::from_burn(&text, file).unwrap();
        assert_eq!(opened.album_artist(), saved.album_artist());
        for (opened, saved) in opened.tracks().iter().zip(saved.tracks()) {
            assert_eq!(opened.typed_title(), saved.typed_title());
            assert_eq!(opened.typed_artist(), saved.typed_artist());
        }
        assert!(!opened.is_changed());
    }

    #[test]
    fn text_from_tags_is_never_saved() {
        let mut saved = project(&["a.wav"], GapMode::Gapless);
        let id = saved.tracks()[0].id();
        saved.set_read_state(
            id,
            ReadState::Ready(crate::TrackInfo {
                title: Some("Tag title".to_owned()),
                artist: Some("Tag artist".to_owned()),
                length: crate::Length::new(44_100, 44_100),
                channels: 2,
            }),
        );
        let text = saved.to_burn(Path::new("mix.burn"));
        assert!(!text.contains("Tag"), "{text}");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(value.get("albumArtist").is_none(), "{text}");
        assert_eq!(value["tracks"][0].as_object().unwrap().len(), 1, "{text}");
    }

    #[test]
    fn version_2_opens_with_its_album_title_and_no_artists() {
        let text = r#"{ "format": "burnarr-project", "version": 2, "albumTitle": "Road Trip",
            "gapMode": "twoSeconds", "tracks": [{ "path": "a.wav" }] }"#;
        let opened = Project::from_burn(text, Path::new("mix.burn")).unwrap();
        assert_eq!(opened.album_title().map(|t| t.as_str()), Some("Road Trip"));
        assert_eq!(opened.album_artist(), None);
        assert_eq!(opened.gap_mode(), GapMode::TwoSeconds);
        assert_eq!(paths(&opened), [PathBuf::from("a.wav")]);
        assert_eq!(opened.tracks()[0].typed_title(), None);
        assert_eq!(opened.tracks()[0].typed_artist(), None);
        assert!(!opened.is_changed());
    }

    #[test]
    fn typed_text_that_breaks_the_rules_is_a_damaged_file() {
        for bad in [r#""★""#, &format!(r#""{}""#, "a".repeat(81)), "42"] {
            for (album_artist, title, artist) in [
                (bad, r#""x""#, r#""x""#),
                (r#""x""#, bad, r#""x""#),
                (r#""x""#, r#""x""#, bad),
            ] {
                let text = format!(
                    r#"{{ "format": "burnarr-project", "version": 3,
                        "albumArtist": {album_artist}, "gapMode": "gapless",
                        "tracks": [{{ "path": "a.wav", "title": {title}, "artist": {artist} }}] }}"#
                );
                assert_eq!(
                    Project::from_burn(&text, Path::new("mix.burn")).unwrap_err(),
                    OpenError::NotAProject,
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn a_newer_version_is_refused() {
        let text = r#"{ "format": "burnarr-project", "version": 4, "somethingNew": [] }"#;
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
        assert_eq!(project_name(None, None), "Untitled");
        assert_eq!(
            project_name(Some(Path::new("D:/Music/Summer mix.burn")), None),
            "Summer mix"
        );
    }

    fn title(text: &str) -> AlbumTitle {
        AlbumTitle::parse(text).unwrap().unwrap()
    }

    #[test]
    fn before_its_first_save_the_name_is_the_album_title() {
        assert_eq!(
            project_name(None, Some(&title("Road Trip '26"))),
            "Road Trip '26"
        );
    }

    #[test]
    fn save_as_suggests_the_album_title_before_the_first_save() {
        assert_eq!(suggested_file_name(None, None), "Untitled.burn");
        assert_eq!(
            suggested_file_name(None, Some(&title("Road Trip '26"))),
            "Road Trip '26.burn"
        );
    }

    #[test]
    fn the_suggestion_drops_what_windows_doesnt_allow_in_file_names() {
        assert_eq!(
            suggested_file_name(None, Some(&title(r#"AC/DC: "Live" <at> Wembley? | 1*2\3"#))),
            "ACDC Live at Wembley 123.burn"
        );
    }

    #[test]
    fn a_title_of_only_disallowed_characters_suggests_untitled() {
        assert_eq!(
            suggested_file_name(None, Some(&title(r#"<>:"/\|?*"#))),
            "Untitled.burn"
        );
        assert_eq!(
            suggested_file_name(None, Some(&title("? / ?"))),
            "Untitled.burn",
            "the spaces left between them are no name either"
        );
    }

    #[test]
    fn a_saved_project_suggests_its_files_name() {
        let file = Path::new("D:/Music/Summer mix.burn");
        assert_eq!(
            suggested_file_name(Some(file), Some(&title("Road Trip '26"))),
            "Summer mix.burn"
        );
    }

    #[test]
    fn a_saved_project_keeps_its_files_name_whatever_the_album_title() {
        let file = Path::new("D:/Music/Summer mix.burn");
        assert_eq!(
            project_name(Some(file), Some(&title("Road Trip '26"))),
            "Summer mix"
        );
    }
}
