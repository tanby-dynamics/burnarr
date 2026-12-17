//! The two commands the installer (`installer/burnarr.iss`) runs Burnarr
//! with, so the "Check for updates when Burnarr starts" checkbox reads and
//! writes `settings.json` through the same code as the app.

use crate::settings::{Settings, SettingsIo};

/// Exits [`ASK`] when the installer should ask, [`ALREADY_CHOSEN`] when
/// `settings.json` already holds the user's choice.
pub const ASKS: &str = "--setup-asks-check-for-updates";
/// Followed by `on` or `off`: writes the user's choice. Exits [`WRITTEN`]
/// when written.
pub const CHECK: &str = "--setup-check-for-updates";

// The exit codes, a contract with `installer/burnarr.iss`.

/// [`ASKS`]: the installer should ask about Updates.
pub const ASK: i32 = 0;
/// [`ASKS`]: `settings.json` already holds the choice, so don't ask.
pub const ALREADY_CHOSEN: i32 = 1;
/// [`CHECK`]: the choice is written.
pub const WRITTEN: i32 = 0;
/// [`CHECK`]: the choice was neither `on` nor `off`.
pub const UNKNOWN_CHOICE: i32 = 2;
/// [`CHECK`]: `settings.json` couldn't be written.
pub const WRITE_FAILED: i32 = 3;

/// Runs the installer command in `args` (the arguments after the program),
/// giving its exit code, or `None` when `args` aren't one.
pub fn run(args: &[String], io: &SettingsIo) -> Option<i32> {
    match args {
        [command] if command == ASKS => Some(if Settings::holds_update_choice(io) {
            ALREADY_CHOSEN
        } else {
            ASK
        }),
        [command, choice] if command == CHECK => {
            let mut settings = Settings::load(io);
            settings.check_for_updates = match choice.as_str() {
                "on" => true,
                "off" => false,
                _ => return Some(UNKNOWN_CHOICE),
            };
            Some(match settings.save(io) {
                Ok(()) => WRITTEN,
                Err(error) => {
                    eprintln!("burnarr: couldn't write settings.json: {error}");
                    WRITE_FAILED
                }
            })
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
    fn the_exit_codes_are_the_ones_the_installer_reads() {
        // `burnarr.iss` checks for exactly these numbers.
        assert_eq!((ASK, ALREADY_CHOSEN), (0, 1));
        assert_eq!((WRITTEN, UNKNOWN_CHOICE, WRITE_FAILED), (0, 2, 3));
    }

    #[test]
    fn asks_when_there_is_no_settings_file() {
        let fake = FakeSettingsFile::missing();
        assert_eq!(run(&args(&[ASKS]), &fake.io()), Some(ASK));
    }

    #[test]
    fn does_not_ask_when_the_choice_is_already_made() {
        for value in ["true", "false", "\"no\""] {
            let fake = FakeSettingsFile::with(&format!(r#"{{ "check_for_updates": {value} }}"#));
            assert_eq!(
                run(&args(&[ASKS]), &fake.io()),
                Some(ALREADY_CHOSEN),
                "{value}"
            );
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
            assert_eq!(run(&args(&[ASKS]), &fake.io()), Some(ASK), "{text:?}");
        }
    }

    #[test]
    fn asks_when_the_file_cannot_be_read() {
        let fake = FakeSettingsFile::missing();
        let mut io = fake.io();
        io.read = std::rc::Rc::new(|| Err(std::io::ErrorKind::PermissionDenied.into()));
        assert_eq!(run(&args(&[ASKS]), &io), Some(ASK));
    }

    #[test]
    fn writes_the_choice_into_a_new_file() {
        for (choice, value) in [("on", true), ("off", false)] {
            let fake = FakeSettingsFile::missing();
            assert_eq!(run(&args(&[CHECK, choice]), &fake.io()), Some(WRITTEN));
            assert_eq!(
                fake.saved(),
                Some(serde_json::json!({ "check_for_updates": value }))
            );
        }
    }

    #[test]
    fn writing_the_choice_keeps_the_other_keys() {
        let fake = FakeSettingsFile::with(
            r#"{ "skipped_version": "0.3.0", "window": { "width": 1280 } }"#,
        );
        assert_eq!(run(&args(&[CHECK, "off"]), &fake.io()), Some(WRITTEN));
        assert_eq!(
            fake.saved(),
            Some(serde_json::json!({
                "check_for_updates": false,
                "skipped_version": "0.3.0",
                "window": { "width": 1280 },
            }))
        );
    }

    #[test]
    fn a_failed_write_or_an_unknown_choice_exits_non_zero() {
        let fake = FakeSettingsFile::missing();
        assert_eq!(
            run(&args(&[CHECK, "maybe"]), &fake.io()),
            Some(UNKNOWN_CHOICE)
        );
        assert_eq!(fake.saved(), None);
        fake.read_only.set(true);
        assert_eq!(run(&args(&[CHECK, "on"]), &fake.io()), Some(WRITE_FAILED));
    }

    #[test]
    fn other_arguments_are_not_installer_commands() {
        let fake = FakeSettingsFile::missing();
        for list in [&[][..], &["album.burn"], &[CHECK], &[ASKS, "extra"]] {
            assert_eq!(run(&args(list), &fake.io()), None, "{list:?}");
        }
    }
}
