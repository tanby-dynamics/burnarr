//! Settings: the user's preferences for Burnarr itself, kept apart from any
//! project, in `settings.json`.

use std::io;
use std::rc::Rc;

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
    /// again when Burnarr starts, as written (`"0.3.0"`).
    pub skipped_version: Option<String>,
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
            skipped_version: skipped.and_then(|v| v.as_str().map(str::to_owned)),
            other: file,
        }
    }

    /// Whether the file through `io` holds a `check_for_updates` key, of any
    /// value: whether the user's choice about Updates is already written.
    pub fn hold_update_choice(io: &SettingsIo) -> bool {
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
            file.insert(SKIPPED_VERSION.into(), version.as_str().into());
        }
        let text = serde_json::to_string_pretty(&Value::Object(file)).map_err(io::Error::other)?;
        (io.write)(&format!("{text}\n"))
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
        assert_eq!(settings.skipped_version.as_deref(), Some("0.3.0"));
    }

    fn saved(fake: &FakeSettingsFile) -> Value {
        serde_json::from_str(fake.text.borrow().as_deref().expect("a file")).unwrap()
    }

    #[test]
    fn saving_writes_both_keys() {
        let fake = FakeSettingsFile::missing();
        let mut settings = Settings::load(&fake.io());
        settings.check_for_updates = false;
        settings.skipped_version = Some("0.3.0".into());
        settings.save(&fake.io()).unwrap();
        assert_eq!(
            saved(&fake),
            serde_json::json!({ "check_for_updates": false, "skipped_version": "0.3.0" })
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
            saved(&fake),
            serde_json::json!({ "check_for_updates": true })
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
            saved(&fake),
            serde_json::json!({
                "check_for_updates": false,
                "window": { "width": 1280 },
                "theme": "night",
            })
        );
    }

    #[test]
    fn saving_replaces_a_malformed_file() {
        let fake = FakeSettingsFile::with("{ not json");
        Settings::load(&fake.io()).save(&fake.io()).unwrap();
        assert_eq!(
            saved(&fake),
            serde_json::json!({ "check_for_updates": true })
        );
    }
}
