//! `gather`: which of the dropped or picked paths are audio, searching
//! folders recursively.

use std::fs;
use std::path::{Path, PathBuf};

use burnarr_audio::{Gathered, gather};

/// A fresh, empty folder under the system temp folder, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("burnarr-gather-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn file(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(&path, b"").expect("write file");
        path
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn files_are_split_into_audio_and_skipped_by_extension() {
    let paths = [
        "D:/Mix/a.flac",
        "D:/Mix/cover.jpg",
        "D:/Mix/b.MP3",
        "D:/Mix/notes",
    ]
    .map(PathBuf::from)
    .to_vec();

    let Gathered { audio, skipped } = gather(paths);

    assert_eq!(audio, ["D:/Mix/a.flac", "D:/Mix/b.MP3"].map(PathBuf::from));
    assert_eq!(
        skipped,
        ["D:/Mix/cover.jpg", "D:/Mix/notes"].map(PathBuf::from)
    );
}

#[test]
fn folders_are_searched_recursively() {
    let dir = TempDir::new("recursive");
    let top = dir.file("01 top.wav");
    let cover = dir.file("cover.jpg");
    let deep = dir.file("Disc 2/More/02 deep.ogg");
    let scan = dir.file("Disc 2/scan.pdf");
    let empty = dir.path().join("Empty");
    fs::create_dir_all(&empty).expect("empty folder");

    let mut gathered = gather(vec![dir.path().to_owned()]);
    gathered.audio.sort();
    gathered.skipped.sort();

    assert_eq!(gathered.audio, sorted(vec![top, deep]));
    assert_eq!(gathered.skipped, sorted(vec![cover, scan]));
}

#[test]
fn a_folder_and_a_file_can_be_gathered_together() {
    let dir = TempDir::new("mixed");
    let inside = dir.file("Album/1.flac");

    let gathered = gather(vec![dir.path().join("Album"), PathBuf::from("D:/x.aiff")]);

    assert_eq!(gathered.audio, [inside, PathBuf::from("D:/x.aiff")]);
    assert!(gathered.skipped.is_empty());
}

fn sorted(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths
}
