use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The file in each cache folder that its burn holds locked, so a sweep
/// at startup can tell a live burn's folder from a stale one.
pub const LOCK_FILE: &str = "burn.lock";

/// The file a burn writes into its cache folder just before the drive gets
/// the disc, holding the drive's letter, and deletes once the drive is done.
/// Finding one at startup means the last burn was cut off mid-write.
pub const MARKER_FILE: &str = "writing";

/// What [`sweep_stale_cache`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sweep {
    /// The drive letter ("E:") of a burn cut off while writing, if any.
    pub interrupted: Option<String>,
}

/// Deletes every cache folder under `root` that no running burn holds:
/// folders whose lock can be taken. A folder another burnarr (or this one)
/// is burning from is locked, so it's left alone. Reports the drive of an
/// interrupted burn from a leftover's marker, once: its folder goes too.
pub fn sweep_stale_cache(root: &Path) -> Sweep {
    let mut sweep = Sweep::default();
    let Ok(entries) = std::fs::read_dir(root) else {
        return sweep;
    };
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        // A folder without its lock file has nothing that could hold it:
        // a burn makes the lock file before anything else.
        let lock = File::options()
            .read(true)
            .write(true)
            .open(dir.join(LOCK_FILE));
        if let Ok(lock) = &lock
            && lock.try_lock().is_err()
        {
            continue;
        }
        if sweep.interrupted.is_none()
            && let Ok(letter) = std::fs::read_to_string(dir.join(MARKER_FILE))
        {
            sweep.interrupted = Some(letter.trim().to_owned());
        }
        // Windows won't delete an open file.
        drop(lock);
        std::fs::remove_dir_all(&dir).ok();
    }
    sweep
}

/// Where caches go: `%TEMP%\burnarr`.
pub fn default_cache_root() -> PathBuf {
    std::env::temp_dir().join("burnarr")
}

/// One burn's folder of converted audio, locked while it exists and deleted
/// when dropped.
#[derive(Debug)]
pub struct Cache {
    dir: PathBuf,
    lock: Option<File>,
}

impl Cache {
    /// Makes a new, empty folder for one burn under `root`.
    pub fn create(root: &Path) -> io::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let id = format!(
            "{}-{nanos:x}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = root.join(id);
        std::fs::create_dir_all(&dir)?;
        let lock = File::create(dir.join(LOCK_FILE))?;
        lock.lock()?;
        Ok(Self {
            dir,
            lock: Some(lock),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where track `number` (1-based) is cached.
    pub fn track_file(&self, number: usize) -> PathBuf {
        self.dir.join(format!("{number:02}.pcm"))
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        // Let go of the lock first: Windows won't delete an open file.
        drop(self.lock.take());
        std::fs::remove_dir_all(&self.dir).ok();
    }
}
