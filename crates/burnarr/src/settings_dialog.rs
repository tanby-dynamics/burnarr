//! File › Settings…: Burnarr's own Settings, changed on OK.

use burnarr_ui::{Button, Check, Dialog, ModalOverlay};
use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*,
};

use crate::settings::Settings;

/// What the Settings dialog asks of its owner.
pub enum SettingsEvent {
    /// OK: save these Settings. The owner closes the dialog once they're
    /// saved, and leaves it open if the save failed.
    Confirm(Settings),
    /// Cancel or Escape: the changes go.
    Cancel,
}

/// The Settings dialog: edits a copy of the Settings, which its owner keeps
/// on [`SettingsEvent::Confirm`]. Its owner puts it beside the window's
/// content, as with the About dialog.
pub struct SettingsDialog {
    settings: Settings,
    check_focus: FocusHandle,
    cancel_focus: FocusHandle,
    ok_focus: FocusHandle,
}

impl SettingsDialog {
    pub fn new(settings: Settings, cx: &mut Context<Self>) -> Self {
        Self {
            settings,
            check_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            ok_focus: cx.focus_handle(),
        }
    }

    fn toggle_check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.settings.check_for_updates = !self.settings.check_for_updates;
        cx.notify();
    }

    fn ok(&mut self, cx: &mut Context<Self>) {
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
        let dialog = Dialog::new("Settings")
            .small()
            .title_selector("settings-title")
            .child(check)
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
                div().debug_selector(|| "settings-ok".into()).child(
                    Button::primary("settings-ok", "OK")
                        .focus(&self.ok_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.ok(cx);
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
                        self.cancel_focus.clone(),
                        self.ok_focus.clone(),
                    ])
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.cancel(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}
