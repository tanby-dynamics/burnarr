//! File › Settings…: Burnarr's own Settings, changed on Save.

use burnarr_ui::{Button, Check, Dialog, ModalOverlay};
use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*,
};

use crate::settings::Settings;

/// What the Settings dialog asks of its owner.
pub enum SettingsEvent {
    /// Save: save these Settings. The owner closes the dialog once they're
    /// saved, and leaves it open if the save failed.
    Confirm(Settings),
    /// Cancel or Escape: the changes go.
    Cancel,
    /// Check now: check for an Update by hand. The owner says when it's
    /// done through [`SettingsDialog::set_checking`].
    CheckNow,
}

/// The Settings dialog: edits a copy of the Settings, which its owner keeps
/// on [`SettingsEvent::Confirm`]. Its owner puts it beside the window's
/// content, as with the About dialog.
pub struct SettingsDialog {
    settings: Settings,
    /// Check now has been asked and hasn't answered yet.
    checking: bool,
    check_focus: FocusHandle,
    check_now_focus: FocusHandle,
    cancel_focus: FocusHandle,
    save_focus: FocusHandle,
}

impl SettingsDialog {
    pub fn new(settings: Settings, cx: &mut Context<Self>) -> Self {
        Self {
            settings,
            checking: false,
            check_focus: cx.focus_handle(),
            check_now_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            save_focus: cx.focus_handle(),
        }
    }

    /// Whether Check now is running: while it is, the button says
    /// "Checking…" and does nothing.
    pub fn set_checking(&mut self, checking: bool, cx: &mut Context<Self>) {
        self.checking = checking;
        cx.notify();
    }

    fn check_now(&mut self, cx: &mut Context<Self>) {
        if !self.checking {
            cx.emit(SettingsEvent::CheckNow);
        }
    }

    fn toggle_check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.settings.check_for_updates = !self.settings.check_for_updates;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Confirm(self.settings.clone()));
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Cancel);
    }
}

impl EventEmitter<SettingsEvent> for SettingsDialog {}

impl Focusable for SettingsDialog {
    /// The checkbox takes the first focus.
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.check_focus.clone()
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let checked = self.settings.check_for_updates;
        let check = div()
            .debug_selector(move || {
                let state = if checked { "on" } else { "off" };
                format!("settings-check-for-updates: {state}")
            })
            .child(
                Check::new(
                    "settings-check-for-updates",
                    "Check for updates when Burnarr starts",
                    checked,
                )
                .focus(&self.check_focus)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_check_for_updates(cx)),
                ),
            );
        let check_now_label = if self.checking {
            "Checking…"
        } else {
            "Check now"
        };
        let dialog = Dialog::new("Settings")
            .small()
            .title_selector("settings-title")
            .child(check)
            .action(
                div().debug_selector(|| "settings-check-now".into()).child(
                    Button::secondary("settings-check-now", check_now_label)
                        .focus(&self.check_now_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.check_now(cx);
                            cx.stop_propagation();
                        })),
                ),
            )
            .action(
                div().debug_selector(|| "settings-cancel".into()).child(
                    Button::secondary("settings-cancel", "Cancel")
                        .focus(&self.cancel_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cancel(cx);
                            cx.stop_propagation();
                        })),
                ),
            )
            .action(
                div().debug_selector(|| "settings-save".into()).child(
                    Button::primary("settings-save", "Save")
                        .focus(&self.save_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.save(cx);
                            cx.stop_propagation();
                        })),
                ),
            );
        let view = cx.entity().downgrade();
        div()
            .debug_selector(|| "settings-dialog".into())
            .absolute()
            .inset_0()
            .child(
                ModalOverlay::new("settings")
                    .focus_order(vec![
                        self.check_focus.clone(),
                        self.check_now_focus.clone(),
                        self.cancel_focus.clone(),
                        self.save_focus.clone(),
                    ])
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.cancel(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}
