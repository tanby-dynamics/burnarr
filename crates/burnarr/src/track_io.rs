//! The real file system behind [`TrackIo`]: the Add tracks and Add folder
//! dialogs, and background reads of each track's file.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use burnarr_audio::ProbeError;
use burnarr_project::{Length, ReadError, ReadState, TrackInfo};

use crate::main_window::{PickFolder, PickTracks, ReadTrack, TrackIo};

pub fn track_io() -> TrackIo {
    TrackIo {
        pick_tracks: pick_tracks(),
        pick_folder: pick_folder(),
        read_track: read_track(),
    }
}

/// The system file dialog, picking several files filtered to audio.
fn pick_tracks() -> PickTracks {
    Rc::new(|window, cx| {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Add tracks")
            .add_filter("Audio files", &burnarr_audio::EXTENSIONS)
            .set_parent(window)
            .pick_files();
        cx.foreground_executor().spawn(async move {
            dialog
                .await
                .map(|files| files.iter().map(|file| file.path().to_owned()).collect())
        })
    })
}

/// The system folder dialog, picking one folder.
fn pick_folder() -> PickFolder {
    Rc::new(|window, cx| {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Add folder")
            .set_parent(window)
            .pick_folder();
        cx.foreground_executor()
            .spawn(async move { dialog.await.map(|folder| folder.path().to_owned()) })
    })
}

/// Probes each file on GPUI's background executor.
pub fn read_track() -> ReadTrack {
    Rc::new(|path: PathBuf, cx| {
        cx.background_executor()
            .spawn(async move { read_state(&path) })
    })
}

fn read_state(path: &Path) -> ReadState {
    match burnarr_audio::probe(path) {
        Ok(probe) => ReadState::Ready(TrackInfo {
            title: probe.title,
            artist: probe.artist,
            length: Length::new(probe.frames, probe.sample_rate),
            channels: probe.channels,
        }),
        Err(ProbeError::Missing) => ReadState::Error(ReadError::Missing),
        Err(ProbeError::Unreadable) => ReadState::Error(ReadError::Unreadable),
    }
}
