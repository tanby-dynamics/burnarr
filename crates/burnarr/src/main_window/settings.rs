//! File › Settings… and Ctrl+,: the Settings dialog, and keeping the
//! Settings it changes.

use gpui::{App, Context, Focusable, PromptLevel, Window, actions, prelude::*};

use crate::settings::Settings;
use crate::settings_dialog::{SettingsDialog, SettingsEvent};

use super::{MainWindow, secondary};

actions!(
    burnarr,
    [
        /// File › Settings… and Ctrl+,.
        OpenSettings,
    ]
);

/// Ctrl+, opens Settings. Bound to the main window's context, so a modal
/// leaves it inert.
pub fn bind_keys(cx: &mut App) {
    let binding = secondary("secondary-,", OpenSettings, Some("MainWindow"), cx);
    cx.bind_keys([binding]);
}

impl MainWindow {
    /// Uses `io` for `settings.json` instead of the real one, and reads
    /// the Settings from it.
    #[cfg(test)]
    pub fn with_settings_io(mut self, io: crate::settings::SettingsIo) -> Self {
        self.settings = Settings::load(&io);
        self.settings_io = io;
        self
    }

    /// The Settings in use: as read at startup, then as last changed, even
    /// when saving them failed.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Makes `settings` the ones in use and saves them. A failed save says
    /// so in a prompt, and the new Settings stay in use for the session.
    /// Returns whether they were saved.
    pub fn save_settings(
        &mut self,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.save_settings_or_say(settings, BACK_TO_SETTINGS, window, cx)
    }

    /// [`Self::save_settings`], with `answer` on the failed save's prompt.
    pub(super) fn save_settings_or_say(
        &mut self,
        settings: Settings,
        answer: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.settings = settings;
        cx.notify();
        match self.settings.save(&self.settings_io) {
            Ok(()) => true,
            Err(error) => {
                let body = format!(
                    "{error}\nBurnarr will use your Settings until it closes. \
                     Check that it can write to its settings folder, then try again."
                );
                drop(window.prompt(
                    PromptLevel::Critical,
                    "Couldn't save Settings",
                    Some(&body),
                    &[answer],
                    cx,
                ));
                false
            }
        }
    }

    /// File › Settings…: opens the Settings dialog with its checkbox
    /// focused. Closing it gives focus back to the window.
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open(window) {
            return;
        }
        let settings = self.settings.clone();
        let dialog = cx.new(|cx| SettingsDialog::new(settings, cx));
        cx.subscribe_in(&dialog, window, |this, dialog, event, window, cx| {
            let close = match event {
                SettingsEvent::Confirm(settings) => {
                    this.save_settings(settings.clone(), window, cx)
                }
                SettingsEvent::Cancel => true,
                SettingsEvent::CheckNow => {
                    this.check_now(dialog.clone(), window, cx);
                    false
                }
            };
            if close {
                this.settings_dialog = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.settings_dialog = Some(dialog);
        cx.notify();
    }
}

/// The one answer to a failed save.
const BACK_TO_SETTINGS: &str = "Back to Settings";

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{Entity, Modifiers, Task, TestAppContext, VisualTestContext};

    use super::super::{MainWindow, TrackIo};
    use crate::settings::fake::FakeSettingsFile;

    /// Opens the window on `file`, the way the app sets up its keys and
    /// prompts.
    fn open_window<'a>(
        cx: &'a mut TestAppContext,
        file: &FakeSettingsFile,
    ) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            super::super::bind_keys(cx);
            burnarr_ui::bind_modal_keys(cx);
            burnarr_ui::bind_menu_keys(cx);
            burnarr_ui::install_prompts(cx);
        });
        let io = TrackIo {
            pick_tracks: Rc::new(|_, _| Task::ready(None)),
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: Rc::new(|_, cx| cx.background_executor().spawn(std::future::pending())),
        };
        let settings_io = file.io();
        let (view, cx) = cx.add_window_view(|window, cx| {
            MainWindow::new(io, window, cx).with_settings_io(settings_io)
        });
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
        cx.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn leak(name: String) -> &'static str {
        Box::leak(name.into_boxed_str())
    }

    fn shown(cx: &mut VisualTestContext, selector: &str) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(leak(selector.to_owned())).is_some()
    }

    fn click(cx: &mut VisualTestContext, selector: &str) {
        let bounds = cx
            .debug_bounds(leak(selector.to_owned()))
            .unwrap_or_else(|| panic!("no {selector}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn open_settings(cx: &mut VisualTestContext) {
        click(cx, "menu-File");
        click(cx, "menu-item-Settings…");
    }

    fn checking(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |this, _| this.settings().check_for_updates)
    }

    #[gpui::test]
    fn file_settings_opens_the_dialog_with_the_saved_choice(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "check_for_updates": false }"#);
        let (_view, cx) = open_window(cx, &file);
        open_settings(cx);
        assert!(shown(cx, "settings-dialog"));
        assert!(shown(cx, "settings-check-for-updates: off"));
    }

    #[gpui::test]
    fn ctrl_comma_opens_the_dialog(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx, &FakeSettingsFile::missing());
        cx.simulate_keystrokes("ctrl-,");
        assert!(shown(cx, "settings-dialog"));
        assert!(shown(cx, "settings-check-for-updates: on"));
    }

    #[gpui::test]
    fn ok_saves_the_change_and_closes(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "theme": "night" }"#);
        let (view, cx) = open_window(cx, &file);
        open_settings(cx);
        click(cx, "settings-check-for-updates");
        assert!(shown(cx, "settings-check-for-updates: off"));
        assert!(checking(&view, cx), "nothing applies before OK");
        assert_eq!(
            file.text.borrow().as_deref(),
            Some(r#"{ "theme": "night" }"#)
        );

        click(cx, "settings-ok");
        assert!(!shown(cx, "settings-dialog"));
        assert!(!checking(&view, cx));
        let saved: serde_json::Value =
            serde_json::from_str(file.text.borrow().as_deref().unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({ "check_for_updates": false, "theme": "night" })
        );
    }

    #[gpui::test]
    fn cancel_and_escape_discard_the_change(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        let (view, cx) = open_window(cx, &file);
        open_settings(cx);
        click(cx, "settings-check-for-updates");
        click(cx, "settings-cancel");
        assert!(!shown(cx, "settings-dialog"));

        cx.simulate_keystrokes("ctrl-,");
        assert!(
            shown(cx, "settings-check-for-updates: on"),
            "the change went"
        );
        click(cx, "settings-check-for-updates");
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "settings-dialog"));

        assert!(checking(&view, cx));
        assert_eq!(*file.text.borrow(), None, "nothing was written");
    }

    #[gpui::test]
    fn a_failed_save_says_so_keeps_the_dialog_open_and_the_choice_for_the_session(
        cx: &mut TestAppContext,
    ) {
        let file = FakeSettingsFile::missing();
        file.read_only.set(true);
        let (view, cx) = open_window(cx, &file);
        open_settings(cx);
        click(cx, "settings-check-for-updates");
        click(cx, "settings-ok");

        assert!(cx.update(|window, _| window.has_active_prompt()));
        assert!(shown(cx, "prompt: Couldn't save Settings"));
        click(cx, "prompt-Back to Settings");
        assert!(!cx.update(|window, _| window.has_active_prompt()));
        assert!(shown(cx, "settings-dialog"), "the dialog stays open");
        assert!(shown(cx, "settings-check-for-updates: off"));
        assert!(!checking(&view, cx), "the choice holds for the session");
        assert_eq!(*file.text.borrow(), None);

        // Saving works again once the folder can be written to.
        file.read_only.set(false);
        click(cx, "settings-ok");
        assert!(!shown(cx, "settings-dialog"));
        assert!(file.text.borrow().is_some());
    }

    #[gpui::test]
    fn the_dialog_keeps_the_keyboard_after_a_failed_save(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        file.read_only.set(true);
        let (view, cx) = open_window(cx, &file);
        cx.simulate_keystrokes("ctrl-,");
        click(cx, "settings-ok");
        // A focused button clicks on the key's release.
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        cx.run_until_parked();
        assert!(!cx.update(|window, _| window.has_active_prompt()));
        assert!(shown(cx, "settings-dialog"));

        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "settings-dialog"));
        assert!(checking(&view, cx));
    }

    #[gpui::test]
    fn a_malformed_file_is_left_alone_until_a_save(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with("{ not json");
        let (view, cx) = open_window(cx, &file);
        assert!(checking(&view, cx));
        open_settings(cx);
        click(cx, "settings-cancel");
        assert_eq!(file.text.borrow().as_deref(), Some("{ not json"));
    }

    #[gpui::test]
    fn menus_and_shortcuts_are_inert_while_settings_is_open(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx, &FakeSettingsFile::missing());
        cx.simulate_keystrokes("ctrl-,");
        cx.simulate_keystrokes("alt-f");
        assert!(!shown(cx, "menu-open-File"));
        click(cx, "menu-Help");
        assert!(!shown(cx, "menu-open-Help"));
        assert!(shown(cx, "settings-dialog"));
    }
}
