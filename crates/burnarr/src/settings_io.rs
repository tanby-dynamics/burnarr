//! The real `settings.json` behind [`SettingsIo`]: `%APPDATA%\Burnarr` on
//! Windows, the platform's config folder elsewhere.

use std::io;
use std::path::PathBuf;
use std::rc::Rc;

use crate::settings::SettingsIo;

pub fn settings_io() -> SettingsIo {
    SettingsIo {
        read: Rc::new(|| std::fs::read_to_string(settings_file()?)),
        write: Rc::new(|text| {
            let file = settings_file()?;
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(file, text)
        }),
    }
}

/// Where `settings.json` lives, or an error when the platform doesn't say
/// where its config folder is.
fn settings_file() -> io::Result<PathBuf> {
    config_folder()
        .map(|folder| folder.join("Burnarr").join("settings.json"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no settings folder"))
}

#[cfg(windows)]
fn config_folder() -> Option<PathBuf> {
    env_path("APPDATA")
}

#[cfg(target_os = "macos")]
fn config_folder() -> Option<PathBuf> {
    env_path("HOME").map(|home| home.join("Library").join("Application Support"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn config_folder() -> Option<PathBuf> {
    env_path("XDG_CONFIG_HOME").or_else(|| env_path("HOME").map(|home| home.join(".config")))
}

#[cfg(not(any(windows, unix)))]
fn config_folder() -> Option<PathBuf> {
    None
}

/// An environment variable holding an absolute path.
#[cfg(any(windows, unix))]
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}
