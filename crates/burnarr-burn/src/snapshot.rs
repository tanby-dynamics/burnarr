use std::path::PathBuf;

use burnarr_project::{BurnBlocked, DiscLayout, GapMode, Project, TrackId, layout};

/// The project as it was when Burn was pressed: the burn works from this,
/// never from the live project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnSnapshot {
    tracks: Vec<SnapshotTrack>,
    layout: DiscLayout,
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
        })
    }

    pub fn tracks(&self) -> &[SnapshotTrack] {
        &self.tracks
    }

    pub fn layout(&self) -> &DiscLayout {
        &self.layout
    }

    /// The Burn dialog's summary well: "8 TRK · 33:32 · GAPLESS".
    pub fn summary(&self) -> String {
        let mode = match self.layout.gap_mode() {
            GapMode::Gapless => "GAPLESS",
            GapMode::TwoSeconds => "2-SECOND GAPS",
        };
        format!(
            "{} TRK · {} · {mode}",
            self.tracks.len(),
            self.layout.capacity().used_text()
        )
    }
}
