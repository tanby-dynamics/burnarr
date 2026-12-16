//! The startup sweep of leftover caches: it deletes every folder no running
//! burn holds, and reports a burn the drive never finished.

use std::path::{Path, PathBuf};

use burnarr_burn::{Cache, LOCK_FILE, MARKER_FILE, sweep_stale_cache};

/// A folder of its own under the temp folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("burnarr-sweep-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// A cache folder a burn left behind: its lock file, unlocked, and a track.
fn leftover(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(LOCK_FILE), b"").unwrap();
    std::fs::write(dir.join("01.pcm"), [0u8; 2352]).unwrap();
    dir
}

#[test]
fn leftover_caches_are_deleted() {
    let root = TempDir::new("leftover");
    let old = leftover(&root.0, "1-a-0");

    let swept = sweep_stale_cache(&root.0);

    assert!(!old.exists());
    assert_eq!(swept.interrupted, None);
}

#[test]
fn a_running_burns_cache_is_left_alone() {
    let root = TempDir::new("running");
    let running = Cache::create(&root.0).unwrap();

    sweep_stale_cache(&root.0);

    assert!(running.dir().join(LOCK_FILE).exists());
}

#[test]
fn a_marker_reports_the_interrupted_burns_drive_then_goes_with_its_folder() {
    let root = TempDir::new("marker");
    let old = leftover(&root.0, "1-b-0");
    std::fs::write(old.join(MARKER_FILE), "E:").unwrap();

    let swept = sweep_stale_cache(&root.0);

    assert_eq!(swept.interrupted.as_deref(), Some("E:"));
    assert!(!old.exists());
    assert_eq!(sweep_stale_cache(&root.0).interrupted, None, "only once");
}

#[test]
fn a_running_burns_marker_isnt_reported() {
    let root = TempDir::new("running-marker");
    let running = Cache::create(&root.0).unwrap();
    std::fs::write(running.dir().join(MARKER_FILE), "F:").unwrap();

    assert_eq!(sweep_stale_cache(&root.0).interrupted, None);
}

#[test]
fn no_cache_folder_is_nothing_to_sweep() {
    let root = TempDir::new("none");

    let swept = sweep_stale_cache(&root.0.join("missing"));

    assert_eq!(swept.interrupted, None);
}
