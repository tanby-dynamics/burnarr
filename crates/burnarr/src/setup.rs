//! The two commands the installer (`installer/burnarr.iss`) runs Burnarr
//! with, so the "Check for updates when Burnarr starts" checkbox reads and
//! writes `settings.json` through the same code as the app.

use crate::settings::{Settings, SettingsIo};

/// Exits 0 when the installer should ask, 1 when `settings.json` already
/// holds the user's choice.
pub const ASKS: &str = "--setup-asks-check-for-updates";
/// Followed by `on` or `off`: writes the user's choice. Exits 0 when written.
pub const CHECK: &str = "--setup-check-for-updates";

/// Runs the installer command in `args` (the arguments after the program),
/// giving its exit code, or `None` when `args` aren't one.
pub fn run(args: &[String], io: &SettingsIo) -> Option<i32> {
    match args {
        [command] if command == ASKS => Some(if Settings::hold_update_choice(io) {
            1
        } else {
            0
        }),
        [command, choice] if command == CHECK => {
            let mut settings = Settings::load(io);
            settings.check_for_updates = match choice.as_str() {
                "on" => true,
                "off" => false,
                _ => return Some(2),
            };
            Some(if settings.save(io).is_ok() { 0 } else { 3 })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fake::FakeSettingsFile;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn asks_when_there_is_no_settings_file() {
        let fake = FakeSettingsFile::missing();
        assert_eq!(run(&args(&[ASKS]), &fake.io()), Some(0));
    }

    #[test]
    fn does_not_ask_when_the_choice_is_already_made() {
        for value in ["true", "false", "\"no\""] {
            let fake = FakeSettingsFile::with(&format!(r#"{{ "check_for_updates": {value} }}"#));
            assert_eq!(run(&args(&[ASKS]), &fake.io()), Some(1), "{value}");
        }
    }

    #[test]
    fn asks_when_the_file_does_not_hold_the_choice() {
        for text in [
            r#"{ "skipped_version": "0.3.0" }"#,
            r#"{ "window": { "check_for_updates": false } }"#,
            r#"{ "check_for_updates": fal"#,
            r#"["check_for_updates"]"#,
            "",
        ] {
            let fake = FakeSettingsFile::with(text);
            assert_eq!(run(&args(&[ASKS]), &fake.io()), Some(0), "{text:?}");
        }
    }

    #[test]
    fn asks_when_the_file_cannot_be_read() {
        let fake = FakeSettingsFile::missing();
        let mut io = fake.io();
        io.read = std::rc::Rc::new(|| Err(std::io::ErrorKind::PermissionDenied.into()));
        assert_eq!(run(&args(&[ASKS]), &io), Some(0));
    }

    fn saved(fake: &FakeSettingsFile) -> serde_json::Value {
        serde_json::from_str(fake.text.borrow().as_deref().expect("a file")).unwrap()
    }

    #[test]
    fn writes_the_choice_into_a_new_file() {
        for (choice, value) in [("on", true), ("off", false)] {
            let fake = FakeSettingsFile::missing();
            assert_eq!(run(&args(&[CHECK, choice]), &fake.io()), Some(0));
            assert_eq!(
                saved(&fake),
                serde_json::json!({ "check_for_updates": value })
            );
        }
    }

    #[test]
    fn writing_the_choice_keeps_the_other_keys() {
        let fake = FakeSettingsFile::with(
            r#"{ "skipped_version": "0.3.0", "window": { "width": 1280 } }"#,
        );
        assert_eq!(run(&args(&[CHECK, "off"]), &fake.io()), Some(0));
        assert_eq!(
            saved(&fake),
            serde_json::json!({
                "check_for_updates": false,
                "skipped_version": "0.3.0",
                "window": { "width": 1280 },
            })
        );
    }

    #[test]
    fn a_failed_write_or_an_unknown_choice_exits_non_zero() {
        let fake = FakeSettingsFile::missing();
        assert_eq!(run(&args(&[CHECK, "maybe"]), &fake.io()), Some(2));
        assert_eq!(*fake.text.borrow(), None);
        fake.read_only.set(true);
        assert_eq!(run(&args(&[CHECK, "on"]), &fake.io()), Some(3));
    }

    #[test]
    fn other_arguments_are_not_installer_commands() {
        let fake = FakeSettingsFile::missing();
        for list in [&[][..], &["album.burn"], &[CHECK], &[ASKS, "extra"]] {
            assert_eq!(run(&args(list), &fake.io()), None, "{list:?}");
        }
    }
}
