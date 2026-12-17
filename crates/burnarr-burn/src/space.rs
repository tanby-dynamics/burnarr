//! Free space where the cache goes, checked before converting so a burn
//! never fills the disk halfway through.

use std::path::{Component, Path};
use std::sync::Arc;

/// Asks how many bytes are free on a path's volume.
type FreeSpace = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// Where burns cache their converted audio, and how to tell how much room
/// there is.
#[derive(Clone)]
pub struct CacheRoot {
    path: std::path::PathBuf,
    free_space: Arc<FreeSpace>,
}

impl CacheRoot {
    /// Caches under `path`, asking the file system how much room it has.
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            path: path.into(),
            free_space: Arc::new(free_space),
        }
    }

    /// Pretends the volume has `bytes` free, whatever it really has.
    pub fn with_free_space(self, bytes: u64) -> Self {
        Self {
            free_space: Arc::new(move |_| Some(bytes)),
            ..self
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bytes free on the cache's volume, when the system says.
    pub fn free(&self) -> Option<u64> {
        (self.free_space)(&self.path)
    }

    /// The volume, as the user knows it: "C:".
    pub fn volume(&self) -> String {
        volume(&self.path)
    }
}

impl std::fmt::Debug for CacheRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("CacheRoot").field(&self.path).finish()
    }
}

impl From<&Path> for CacheRoot {
    fn from(path: &Path) -> Self {
        Self::new(path)
    }
}

impl From<&std::path::PathBuf> for CacheRoot {
    fn from(path: &std::path::PathBuf) -> Self {
        Self::new(path.clone())
    }
}

impl From<std::path::PathBuf> for CacheRoot {
    fn from(path: std::path::PathBuf) -> Self {
        Self::new(path)
    }
}

impl From<&CacheRoot> for CacheRoot {
    fn from(root: &CacheRoot) -> Self {
        root.clone()
    }
}

/// "C:" for a path on drive C; the path's root elsewhere.
fn volume(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            let prefix = prefix.as_os_str().to_string_lossy().into_owned();
            prefix
                .strip_prefix(r"\\?\")
                .unwrap_or(&prefix)
                .trim_end_matches('\\')
                .to_owned()
        }
        _ => "/".into(),
    }
}

/// Bytes free to this user on `path`'s volume. `path` needn't exist yet:
/// its nearest existing ancestor is asked.
#[cfg(windows)]
fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let existing = path.ancestors().find(|p| p.exists())?;
    let wide: Vec<u16> = existing
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free = 0u64;
    // SAFETY: `wide` is a NUL-terminated path; the out-pointers are valid
    // or null, as the API allows.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

/// Not asked off Windows yet: the check is skipped.
#[cfg(not(windows))]
fn free_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_windows_path_is_on_its_drive_letter() {
        assert_eq!(volume(Path::new(r"C:\Users\me\AppData\Local\Temp")), "C:");
        assert_eq!(volume(Path::new(r"\\?\D:\temp")), "D:");
    }

    #[cfg(windows)]
    #[test]
    fn the_temp_folders_volume_has_some_free_space() {
        let root = CacheRoot::new(std::env::temp_dir().join("burnarr-not-made-yet"));
        assert!(root.free().is_some_and(|bytes| bytes > 0));
    }

    #[test]
    fn free_space_can_be_pretended() {
        assert_eq!(
            CacheRoot::new("anywhere").with_free_space(312).free(),
            Some(312)
        );
    }
}
