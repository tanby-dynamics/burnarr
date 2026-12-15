//! Turning dropped or picked paths into the audio files among them.

use std::fs;
use std::path::{Path, PathBuf};

/// The paths of one add, split by [`gather`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// Files burnarr reads, judged by extension, in the order found.
    pub audio: Vec<PathBuf>,
    /// Files that aren't audio, in the order found.
    pub skipped: Vec<PathBuf>,
}

/// Splits `paths` into audio files and skipped files. Folders are searched
/// recursively, each folder's files before its subfolders, both in name
/// order ignoring case; folders themselves are never skipped. A path that
/// isn't a folder counts as a file, even if it doesn't
/// exist, so a missing file still becomes a track that reports itself
/// missing. Symbolic links to folders are not followed, which rules out
/// loops. Blocks on file I/O: call it off the UI thread.
pub fn gather(paths: impl IntoIterator<Item = PathBuf>) -> Gathered {
    let mut gathered = Gathered::default();
    for path in paths {
        if path.is_dir() {
            search(path, &mut gathered);
        } else {
            gathered.sort(path);
        }
    }
    gathered
}

impl Gathered {
    fn sort(&mut self, file: PathBuf) {
        if crate::is_supported(&file) {
            self.audio.push(file);
        } else {
            self.skipped.push(file);
        }
    }
}

fn search(dir: PathBuf, gathered: &mut Gathered) {
    // An unreadable folder adds nothing; there is no file to report.
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            folders.push(path);
        } else if kind.is_symlink() {
            // Follow links to files only.
            if fs::metadata(&path).is_ok_and(|meta| meta.is_file()) {
                files.push(path);
            }
        } else {
            files.push(path);
        }
    }
    files.sort_by_key(|path| name_key(path));
    folders.sort_by_key(|path| name_key(path));
    for file in files {
        gathered.sort(file);
    }
    for folder in folders {
        search(folder, gathered);
    }
}

fn name_key(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
