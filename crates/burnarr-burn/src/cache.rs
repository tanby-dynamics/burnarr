use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The file in each cache folder that its burn holds locked, so a sweep
/// at startup can tell a live burn's folder from a stale one.
pub const LOCK_FILE: &str = "burn.lock";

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
