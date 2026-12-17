//! Settings: the user's preferences for Burnarr itself, kept apart from any
//! project, in `settings.json`.

use std::io;
use std::rc::Rc;

use burnarr_update::Version;
use serde_json::{Map, Value};

/// The file's keys, a contract with the installer, which writes the first
/// `check_for_updates`.
const CHECK_FOR_UPDATES: &str = "check_for_updates";
const SKIPPED_VERSION: &str = "skipped_version";

/// Reads the settings file's text; an error of kind `NotFound` means there
/// is none yet.
pub type ReadSettings = Rc<dyn Fn() -> io::Result<String>>;
/// Replaces the settings file with this text.
pub type WriteSettings = Rc<dyn Fn(&str) -> io::Result<()>>;

/// How Burnarr reaches `settings.json`: swapped for a fake in tests.
#[derive(Clone)]
pub struct SettingsIo {
    pub read: ReadSettings,
    pub write: WriteSettings,
}

/// The user's Settings, as `settings.json` holds them:
///
/// ```json
/// { "check_for_updates": true, "skipped_version": "0.3.0" }
/// ```
///
/// Both keys are optional, and keys Burnarr doesn't know are kept when the
/// file is rewritten.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Whether to check for Updates when Burnarr starts: on unless the file
    /// says `false`. A missing file or key, or a malformed file, means on.
    pub check_for_updates: bool,
    /// The Skipped version: the Update the user chose not to hear about
    /// again when Burnarr starts. The file holds it as a string
    /// (`"0.3.0"`); one that isn't a version is ignored.
    pub skipped_version: Option<Version>,
    /// The file's other keys, written back as they were.
    other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            check_for_updates: true,
            skipped_version: None,
            other: Map::new(),
        }
    }
}

impl Settings {
    /// Reads the Settings through `io`. A missing or malformed file gives
    /// the defaults, and is left as it is until the next save.
    pub fn load(io: &SettingsIo) -> Self {
        let Ok(text) = (io.read)() else {
            return Self::default();
        };
        let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(&text) else {
            return Self::default();
        };
        let check = file.remove(CHECK_FOR_UPDATES);
        let skipped = file.remove(SKIPPED_VERSION);
        Self {
            check_for_updates: check != Some(Value::Bool(false)),
            skipped_version: skipped
                .as_ref()
                .and_then(Value::as_str)
                .and_then(|text| Version::parse(text).ok()),
            other: file,
        }
    }

    /// Whether the file through `io` holds a `check_for_updates` key, of any
    /// value: whether the user's choice about Updates is already written.
    pub fn holds_update_choice(io: &SettingsIo) -> bool {
        let Ok(text) = (io.read)() else {
            return false;
        };
        matches!(
            serde_json::from_str::<Value>(&text),
            Ok(Value::Object(file)) if file.contains_key(CHECK_FOR_UPDATES)
        )
    }

    /// Writes the Settings through `io`, replacing the whole file.
    pub fn save(&self, io: &SettingsIo) -> io::Result<()> {
        let mut file = self.other.clone();
        file.insert(CHECK_FOR_UPDATES.into(), self.check_for_updates.into());
        if let Some(version) = &self.skipped_version {
            file.insert(SKIPPED_VERSION.into(), version.to_string().into());
        }
        let text = serde_json::to_string_pretty(&Value::Object(file)).map_err(io::Error::other)?;
        (io.write)(&format!("{text}\n"))
    }
}

/// The body of the "Couldn't save settings" prompt: what happened, that the
/// new settings hold until Burnarr closes, and what to do. It never shows
/// `error`'s own text, which goes to stderr instead.
pub fn save_failed_detail(error: &io::Error) -> String {
    let (what, todo) = match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => (
            "Burnarr isn't allowed to write to its settings folder.",
            Some("Check that the folder isn't read-only, then try again."),
        ),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => (
            "The drive with Burnarr's settings folder is full.",
            Some("Free up some space, then try again."),
        ),
        // The platform doesn't say where its config folder is: trying
        // again won't help.
        io::ErrorKind::NotFound => (
            "Burnarr couldn't find a folder to keep its settings in.",
            None,
        ),
        _ => (
            "Burnarr couldn't write its settings file.",
            Some("Try again in a moment."),
        ),
    };
    let held = "It will use your new settings until it closes.";
    match todo {
        Some(todo) => format!("{what} {held} {todo}"),
        None => format!("{what} {held}"),
    }
}

/// An in-memory `settings.json` for tests.
#[cfg(test)]
pub mod fake {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Clone, Default)]
    pub struct FakeSettingsFile {
        /// The file's text, or `None` while there's no file.
        pub text: Rc<RefCell<Option<String>>>,
        /// While set, writes fail as a read-only folder's would.
        pub read_only: Rc<Cell<bool>>,
    }

    impl FakeSettingsFile {
        pub fn missing() -> Self {
            Self::default()
        }

        pub fn with(text: &str) -> Self {
            let fake = Self::default();
            *fake.text.borrow_mut() = Some(text.to_owned());
            fake
        }

        pub fn io(&self) -> SettingsIo {
            let text = self.text.clone();
            let read: ReadSettings = Rc::new(move || {
                text.borrow()
                    .clone()
                    .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
            });
            let text = self.text.clone();
            let read_only = self.read_only.clone();
            let write: WriteSettings = Rc::new(move |new: &str| {
                if read_only.get() {
                    return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                }
                *text.borrow_mut() = Some(new.to_owned());
                Ok(())
            });
            SettingsIo { read, write }
        }

        /// The file's JSON, or `None` while there's no file.
        pub fn saved(&self) -> Option<Value> {
            self.text
                .borrow()
                .as_deref()
                .map(|text| serde_json::from_str(text).expect("JSON"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeSettingsFile;
    use super::*;

    #[test]
    fn a_missing_file_checks_for_updates() {
        let fake = FakeSettingsFile::missing();
        let settings = Settings::load(&fake.io());
        assert!(settings.check_for_updates);
        assert_eq!(settings.skipped_version, None);
    }

    #[test]
    fn an_explicit_false_turns_checking_off() {
        let fake = FakeSettingsFile::with(r#"{ "check_for_updates": false }"#);
        assert!(!Settings::load(&fake.io()).check_for_updates);
    }

    #[test]
    fn a_missing_key_checks_for_updates() {
        let fake = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        assert!(Settings::load(&fake.io()).check_for_updates);
    }

    #[test]
    fn anything_but_false_checks_for_updates() {
        for value in ["true", "\"false\"", "0", "null"] {
            let fake = FakeSettingsFile::with(&format!(r#"{{ "check_for_updates": {value} }}"#));
            assert!(Settings::load(&fake.io()).check_for_updates, "{value}");
        }
    }

    #[test]
    fn a_malformed_file_checks_for_updates_and_is_left_untouched() {
        for text in ["{ \"check_for_updates\": fal", "[false]", ""] {
            let fake = FakeSettingsFile::with(text);
            assert!(Settings::load(&fake.io()).check_for_updates, "{text:?}");
            assert_eq!(fake.text.borrow().as_deref(), Some(text));
        }
    }

    #[test]
    fn the_skipped_version_is_read() {
        let fake =
            FakeSettingsFile::with(r#"{ "check_for_updates": true, "skipped_version": "0.3.0" }"#);
        let settings = Settings::load(&fake.io());
        assert_eq!(settings.skipped_version, Some(Version::new(0, 3, 0)));
    }

    #[test]
    fn a_failed_save_says_what_happened_and_what_to_do_without_the_raw_error() {
        let raw = "Access is denied. (os error 5)";
        for (kind, expected) in [
            (
                io::ErrorKind::PermissionDenied,
                "Burnarr isn't allowed to write to its settings folder. \
                 It will use your new settings until it closes. \
                 Check that the folder isn't read-only, then try again.",
            ),
            (
                io::ErrorKind::StorageFull,
                "The drive with Burnarr's settings folder is full. \
                 It will use your new settings until it closes. \
                 Free up some space, then try again.",
            ),
            (
                io::ErrorKind::NotFound,
                "Burnarr couldn't find a folder to keep its settings in. \
                 It will use your new settings until it closes.",
            ),
            (
                io::ErrorKind::Other,
                "Burnarr couldn't write its settings file. \
                 It will use your new settings until it closes. \
                 Try again in a moment.",
            ),
        ] {
            let error = io::Error::new(kind, raw);
            assert_eq!(save_failed_detail(&error), expected, "{kind:?}");
        }
    }

    #[test]
    fn a_skipped_version_that_isnt_a_version_is_ignored() {
        for value in ["\"soon\"", "\"\"", "3", "null"] {
            let fake = FakeSettingsFile::with(&format!(r#"{{ "skipped_version": {value} }}"#));
            assert_eq!(Settings::load(&fake.io()).skipped_version, None, "{value}");
        }
    }

    #[test]
    fn saving_writes_both_keys() {
        let fake = FakeSettingsFile::missing();
        let mut settings = Settings::load(&fake.io());
        settings.check_for_updates = false;
        settings.skipped_version = Some(Version::new(0, 3, 0));
        settings.save(&fake.io()).unwrap();
        assert_eq!(
            fake.saved(),
            Some(serde_json::json!({ "check_for_updates": false, "skipped_version": "0.3.0" }))
        );
        assert_eq!(Settings::load(&fake.io()), settings);
    }

    #[test]
    fn saving_without_a_skipped_version_leaves_it_out() {
        let fake = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let mut settings = Settings::load(&fake.io());
        settings.skipped_version = None;
        settings.save(&fake.io()).unwrap();
        assert_eq!(
            fake.saved(),
            Some(serde_json::json!({ "check_for_updates": true }))
        );
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let fake = FakeSettingsFile::with(
            r#"{ "check_for_updates": true, "window": { "width": 1280 }, "theme": "night" }"#,
        );
        let mut settings = Settings::load(&fake.io());
        settings.check_for_updates = false;
        settings.save(&fake.io()).unwrap();
        assert_eq!(
            fake.saved(),
            Some(serde_json::json!({
                "check_for_updates": false,
                "window": { "width": 1280 },
                "theme": "night",
            }))
        );
    }

    #[test]
    fn saving_replaces_a_malformed_file() {
        let fake = FakeSettingsFile::with("{ not json");
        Settings::load(&fake.io()).save(&fake.io()).unwrap();
        assert_eq!(
            fake.saved(),
            Some(serde_json::json!({ "check_for_updates": true }))
        );
    }
}
