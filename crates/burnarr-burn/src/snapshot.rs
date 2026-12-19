use std::path::PathBuf;

use burnarr_project::{
    AdaptedText, AlbumTitle, Artist, BurnBlocked, DiscLayout, Project, TrackId, layout,
};

use crate::cd_text::{CdText, DiscText, Names};

/// The project as it was when Burn was pressed: the burn works from this,
/// never from the live project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnSnapshot {
    tracks: Vec<SnapshotTrack>,
    layout: DiscLayout,
    cd_text: Option<CdText>,
}

/// One track to burn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotTrack {
    /// The project's track, to mark it if it can't be converted.
    pub id: TrackId,
    pub path: PathBuf,
    pub title: String,
    pub file_name: String,
    /// Exactly how many 44.1 kHz samples the track converts to.
    pub cd_samples: u64,
}

impl BurnSnapshot {
    /// Takes a snapshot of a project that can burn, or says why it can't.
    pub fn new(project: &Project) -> Result<Self, BurnBlocked> {
        if let Some(blocked) = project.burn_blocked() {
            return Err(blocked);
        }
        let tracks = project
            .tracks()
            .iter()
            .map(|track| SnapshotTrack {
                id: track.id(),
                path: track.path().to_owned(),
                title: track.title().to_owned(),
                file_name: track.file_name().to_owned(),
                cd_samples: track.length().map_or(0, |length| length.cd_samples()),
            })
            .collect();
        Ok(Self {
            tracks,
            layout: layout(project),
            cd_text: cd_text(project),
        })
    }

    pub fn tracks(&self) -> &[SnapshotTrack] {
        &self.tracks
    }

    pub fn layout(&self) -> &DiscLayout {
        &self.layout
    }

    /// The project's titles and artists as CD-Text. `None` when it has only
    /// its files' names to go by: no Album title, no Album artist, and no
    /// track with a typed or tagged title or artist.
    pub fn cd_text(&self) -> Option<&CdText> {
        self.cd_text.as_ref()
    }

    /// The Burn dialog's summary well: "8 TRK · 33:32 · GAPLESS".
    pub fn summary(&self) -> String {
        let mode = self.layout.gap_mode().name().to_uppercase();
        format!(
            "{} TRK · {} · {mode}",
            self.tracks.len(),
            self.layout.capacity().used_text()
        )
    }
}

/// What [`BurnSnapshot::cd_text`] holds. A project that can burn has 1 to 99
/// tracks, so encoding can't fail; should it ever, the burn goes ahead
/// without.
fn cd_text(project: &Project) -> Option<CdText> {
    let tracks = project.tracks();
    let has_names = project.album_title().is_some()
        || project.album_artist().is_some()
        || tracks
            .iter()
            .any(|track| !track.title_is_file_name() || track.own_artist().is_some());
    if !has_names {
        return None;
    }
    let names = |title: Option<&str>, artist: Option<&str>| Names {
        title: AdaptedText::adapt(title.unwrap_or_default()),
        artist: AdaptedText::adapt(artist.unwrap_or_default()),
    };
    let disc = DiscText {
        album: names(
            project.album_title().map(AlbumTitle::as_str),
            project.album_artist().map(Artist::as_str),
        ),
        tracks: tracks
            .iter()
            .map(|track| {
                let title = if track.title_is_file_name() {
                    track.file_stem()
                } else {
                    track.title()
                };
                names(Some(title), project.track_artist(track))
            })
            .collect(),
    };
    CdText::encode(&disc).ok()
}
#[cfg(test)]
mod tests {
    use burnarr_project::{Length, ReadState, TrackInfo, TrackTitle};

    use super::*;
    use crate::cd_text;

    /// A project of `tracks` ten-second tracks, "01 denim heart.flac" and
    /// on, each with these tags.
    fn project(tracks: usize, title: Option<&str>, artist: Option<&str>) -> Project {
        let mut project = Project::new();
        let ids = project
            .add((1..=tracks).map(|n| PathBuf::from(format!("D:/Mix/{n:02} denim heart.flac"))));
        for id in ids {
            project.set_read_state(
                id,
                ReadState::Ready(TrackInfo {
                    title: title.map(str::to_owned),
                    artist: artist.map(str::to_owned),
                    length: Length::new(441_000, 44_100),
                    channels: 2,
                }),
            );
        }
        project
    }

    fn snapshot(project: &Project) -> BurnSnapshot {
        BurnSnapshot::new(project).expect("a burnable project")
    }

    #[test]
    fn any_title_or_artist_but_a_files_name_makes_cd_text() {
        let untagged = || project(2, None, None);
        assert_eq!(snapshot(&untagged()).cd_text(), None);
        // Blank tags are no tags.
        assert_eq!(snapshot(&project(2, Some(" "), Some(""))).cd_text(), None);

        let mut album_title = untagged();
        album_title.set_album_title(AlbumTitle::parse("Road Trip '26").unwrap());
        let mut album_artist = untagged();
        album_artist.set_album_artist(Artist::parse("Various").unwrap());
        let mut typed_title = untagged();
        let last = typed_title.tracks()[1].id();
        typed_title.set_track_title(last, TrackTitle::parse("Closer").unwrap());
        let mut typed_artist = untagged();
        typed_artist.set_track_artist(last, Artist::parse("Mia").unwrap());
        for (what, project) in [
            ("an Album title", album_title),
            ("an Album artist", album_artist),
            ("a typed title", typed_title),
            ("a typed artist", typed_artist),
            ("a tag title", project(2, Some("Closer"), None)),
            ("a tag artist", project(2, None, Some("Mia"))),
        ] {
            assert!(snapshot(&project).cd_text().is_some(), "{what}");
        }
    }

    #[test]
    fn text_cd_text_cant_hold_is_adapted() {
        let snapshot = snapshot(&project(1, Some("Don’t Stop"), Some("Dvořák")));
        let packs = snapshot.cd_text().unwrap().packs().concat();
        let track = cd_text::read(&packs).tracks.remove(0);
        assert_eq!(track.title, "Don't Stop");
        assert_eq!(track.artist, "Dvorák");
    }

    #[test]
    fn more_text_than_a_disc_holds_is_shortened() {
        let long = "x".repeat(80);
        let fits = snapshot(&project(10, Some(&long), Some(&long)));
        assert!(!fits.cd_text().unwrap().is_shortened());
        let full = snapshot(&project(99, Some(&long), Some(&long)));
        assert!(full.cd_text().unwrap().is_shortened());
    }
}
