//! File › Project properties…, Ctrl+P, Alt+Enter and the header's pencil:
//! the Project properties dialog, and setting what it applies.

use gpui::{App, Context, Focusable, KeyBinding, SharedString, Window, actions, prelude::*};

use crate::properties_dialog::{ProjectProperties, PropertiesDialog, PropertiesEvent};

use super::{MainWindow, secondary};

actions!(
    burnarr,
    [
        /// File › Project properties…, Ctrl+P and Alt+Enter.
        OpenProperties,
    ]
);

/// Ctrl+P and Alt+Enter open Project properties. Bound to the main
/// window's context, so a modal leaves them inert.
pub fn bind_keys(cx: &mut App) {
    let main = Some("MainWindow");
    let ctrl_p = secondary("secondary-p", OpenProperties, main, cx);
    cx.bind_keys([ctrl_p, KeyBinding::new("alt-enter", OpenProperties, main)]);
}

impl MainWindow {
    /// What the header shows: the Album title, else the project's name.
    pub(super) fn header_title(&self) -> SharedString {
        match self.project.album_title() {
            Some(title) => title.as_str().to_owned().into(),
            None => self.name().into(),
        }
    }

    /// Opens the Project properties dialog with the Album title focused.
    /// Closing it gives focus back to the window.
    pub(super) fn open_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open(window) {
            return;
        }
        let properties = ProjectProperties {
            album_title: self.project.album_title().cloned(),
        };
        let dialog = cx.new(|cx| PropertiesDialog::new(&properties, window, cx));
        cx.subscribe_in(&dialog, window, |this, _, event, window, cx| {
            if let PropertiesEvent::Apply(properties) = event {
                this.project.set_album_title(properties.album_title.clone());
            }
            this.properties_dialog = None;
            window.focus(&this.focus, cx);
            cx.notify();
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.properties_dialog = Some(dialog);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::super::MainWindow;
    use super::super::test_support::{click, open_window, shown};

    /// Opens the window, active as it is while the user types: GPUI tells
    /// a field it lost focus only in an active window.
    fn open(cx: &mut TestAppContext) -> (Entity<MainWindow>, &mut VisualTestContext) {
        let (view, cx) = open_window(cx, |window| window);
        // The test platform starts the window off as its active one without
        // telling it, so the window only learns it's active from a change.
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (view, cx)
    }

    fn album_title(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
        view.read_with(cx, |this, _| {
            this.project()
                .album_title()
                .map(|title| title.as_str().to_owned())
        })
    }

    fn changed(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |this, _| this.project().is_changed())
    }

    /// Opens the dialog with Ctrl+P, replaces the Album title with `text`
    /// and presses Enter.
    fn apply_title(cx: &mut VisualTestContext, text: &str) {
        cx.simulate_keystrokes("ctrl-p");
        assert!(shown(cx, "properties-dialog"));
        cx.simulate_keystrokes("ctrl-a backspace");
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
    }

    #[gpui::test]
    fn file_project_properties_opens_the_dialog_focused_on_the_album_title(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open(cx);
        click(cx, "menu-File");
        click(cx, "menu-item-Project properties…");
        assert!(shown(cx, "properties-dialog"));
        assert!(shown(cx, "properties-title"));

        cx.simulate_input("Road Trip '26");
        click(cx, "properties-apply");

        assert!(!shown(cx, "properties-dialog"));
        assert_eq!(album_title(&view, cx).as_deref(), Some("Road Trip '26"));
    }

    #[gpui::test]
    fn ctrl_p_alt_enter_and_the_pencil_open_it(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);
        for open in ["ctrl-p", "alt-enter"] {
            cx.simulate_keystrokes(open);
            assert!(shown(cx, "properties-dialog"), "{open}");
            cx.simulate_keystrokes("escape");
            assert!(!shown(cx, "properties-dialog"));
        }
        click(cx, "edit-properties");
        assert!(shown(cx, "properties-dialog"));
    }

    #[gpui::test]
    fn it_doesnt_open_while_another_modal_is_open(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);
        cx.simulate_keystrokes("ctrl-,");
        assert!(shown(cx, "settings-dialog"));
        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_keystrokes("alt-enter");
        click(cx, "edit-properties");
        assert!(!shown(cx, "properties-dialog"));
        assert!(shown(cx, "settings-dialog"));

        // Nor does a second one open over the first.
        cx.simulate_keystrokes("escape ctrl-p");
        assert!(shown(cx, "properties-dialog"));
        click(cx, "edit-properties");
        cx.simulate_keystrokes("ctrl-p");
        assert!(shown(cx, "properties-dialog"));
    }

    #[gpui::test]
    fn apply_sets_the_title_shows_it_in_the_header_and_marks_the_project_changed(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open(cx);
        assert!(shown(cx, "header-title: Untitled"));

        apply_title(cx, "  Road Trip '26 ");

        assert!(!shown(cx, "properties-dialog"));
        assert_eq!(album_title(&view, cx).as_deref(), Some("Road Trip '26"));
        assert!(shown(cx, "header-title: Road Trip '26"), "trimmed");
        assert!(changed(&view, cx));

        // Clearing it goes back to the project's name.
        apply_title(cx, "   ");
        assert_eq!(album_title(&view, cx), None);
        assert!(shown(cx, "header-title: Untitled"));
    }

    #[gpui::test]
    fn the_dialog_opens_with_the_current_title(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        apply_title(cx, "Road Trip '26");
        cx.simulate_keystrokes("ctrl-p end");
        cx.simulate_input(" (B-sides)");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            album_title(&view, cx).as_deref(),
            Some("Road Trip '26 (B-sides)")
        );
    }

    #[gpui::test]
    fn applying_the_same_title_is_no_change(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        apply_title(cx, "");
        assert!(!changed(&view, cx), "still no title");

        apply_title(cx, "Road Trip '26");
        view.update(cx, |this, _| this.project.mark_saved());
        apply_title(cx, "Road Trip '26 ");
        assert!(!changed(&view, cx), "the same title once trimmed");
    }

    #[gpui::test]
    fn cancel_and_escape_change_nothing(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_input("Road Trip '26");
        click(cx, "properties-cancel");
        assert!(!shown(cx, "properties-dialog"));

        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_input("Road Trip '26");
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "properties-dialog"));

        assert_eq!(album_title(&view, cx), None);
        assert!(!changed(&view, cx));
        assert!(shown(cx, "header-title: Untitled"));
    }

    #[gpui::test]
    fn a_title_too_long_shows_its_error_on_apply_and_keeps_apply_off_until_fixed(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_input(&"a".repeat(81));
        let error = "properties-album-title-error: CD-Text titles are limited to 80 characters.";
        assert!(
            !shown(cx, error),
            "no error while typing it for the first time"
        );
        assert!(!shown(cx, "properties-apply-off"));

        cx.simulate_keystrokes("enter");
        assert!(shown(cx, "properties-dialog"), "nothing applied");
        assert!(shown(cx, error));
        assert!(shown(cx, "properties-apply-off"));
        click(cx, "properties-apply");
        cx.simulate_keystrokes("enter");
        assert!(shown(cx, "properties-dialog"), "Apply is off");
        assert_eq!(album_title(&view, cx), None);

        cx.simulate_keystrokes("backspace");
        assert!(!shown(cx, error), "the error goes as soon as it's fixed");
        assert!(!shown(cx, "properties-apply-off"));
        cx.simulate_keystrokes("enter");
        assert!(!shown(cx, "properties-dialog"));
        assert_eq!(album_title(&view, cx), Some("a".repeat(80)));
    }

    #[gpui::test]
    fn leaving_the_field_shows_its_error_naming_the_character(cx: &mut TestAppContext) {
        let (_view, cx) = open(cx);
        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_input("Summer ★ mix");
        cx.simulate_keystrokes("tab");
        assert!(shown(
            cx,
            "properties-album-title-error: CD-Text titles can't hold “★”. \
             Use letters, digits and punctuation from Western European languages."
        ));
        assert!(shown(cx, "properties-apply-off"));
    }
}
