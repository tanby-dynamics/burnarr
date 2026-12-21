//! The menu bar (File, Edit, Disc, Help) and the track context menu. Each
//! item dispatches the same action as its shortcut, and an item that's off
//! says why in the menu, unless the list already shows it.

use burnarr_project::{Direction, MoveBlocked, ReadError, ReadState, TrackId};
use burnarr_ui::{ContextMenu, FocusMenuBar, Menu, MenuBar, MenuItem, OpenMenu, PreviewLook};
use gpui::{App, Context, Focusable, KeyBinding, Pixels, Point, Window, actions, prelude::*};

use crate::about::{self, AboutDialog};

use super::preview::{PAUSE_PREVIEW, PreviewMenuTrack, previewable};
use super::project_file::{NewProject, OpenProject, SaveProject, SaveProjectAs};
use super::properties::OpenProperties;
use super::settings::OpenSettings;
use super::track_details::OpenTrackDetails;
use super::{AddFolder, AddTracks, MainWindow, MoveDown, MoveUp, Remove, SelectAll, secondary};

actions!(
    burnarr,
    [
        /// File › Exit: closes the window, asking about unsaved changes.
        Exit,
        /// Disc › Burn… and Ctrl+B.
        Burn,
        /// Help › About Burnarr….
        About,
    ]
);

/// Why Remove is off with nothing selected.
const SELECT_TO_REMOVE: &str = "Select tracks to remove";
/// Why Preview is off on a row still being read, or whose file is missing
/// or can't be read: the row's own words.
const STILL_READING: &str = "Still reading this track";
const FILE_NOT_FOUND: &str = "File not found";
const CANT_READ: &str = "Can't read this file";

/// Alt+F, Alt+E, Alt+D and Alt+H open the menus; F10 focuses File.
/// Bound to the main window's context, so a modal, which takes focus out of
/// it, leaves them inert.
pub fn bind_keys(cx: &mut App) {
    let main = Some("MainWindow");
    let burn = secondary("secondary-b", Burn, main, cx);
    cx.bind_keys([
        KeyBinding::new("alt-f", OpenMenu(0), main),
        KeyBinding::new("alt-e", OpenMenu(1), main),
        KeyBinding::new("alt-d", OpenMenu(2), main),
        KeyBinding::new("alt-h", OpenMenu(3), main),
        KeyBinding::new("f10", FocusMenuBar, main),
        burn,
    ]);
}

impl MainWindow {
    /// Whether a modal is open: the menus and app shortcuts are inert.
    pub(super) fn modal_open(&self, window: &Window) -> bool {
        window.has_active_prompt()
            || self.is_locked()
            || self.about.is_some()
            || self.settings_dialog.is_some()
            || self.properties_dialog.is_some()
            || self.track_details_dialog.is_some()
    }

    /// Help › About Burnarr…: opens the About dialog with Close focused.
    /// Closing it gives focus back to the window.
    fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open(window) {
            return;
        }
        let about = cx.new(AboutDialog::new);
        cx.subscribe_in(&about, window, |this, _, _: &about::Closed, window, cx| {
            this.about = None;
            window.focus(&this.focus, cx);
            cx.notify();
        })
        .detach();
        window.focus(&about.focus_handle(cx), cx);
        self.about = Some(about);
        cx.notify();
    }

    /// The menu bar, inert while a modal is open.
    pub(super) fn menu_bar(&self, window: &Window) -> MenuBar {
        MenuBar::new(self.menu_bar.clone(), self.menus()).inert(self.modal_open(window))
    }

    /// File, Edit, Disc and Help, with each item's reason for being off.
    pub(super) fn menus(&self) -> Vec<Menu> {
        let file = Menu::new("File")
            .item(MenuItem::new("New project", NewProject).shortcut("CTRL+N"))
            .item(MenuItem::new("Open project…", OpenProject).shortcut("CTRL+SHIFT+O"))
            .separator()
            .item(MenuItem::new("Save", SaveProject).shortcut("CTRL+S"))
            .item(MenuItem::new("Save as…", SaveProjectAs).shortcut("CTRL+SHIFT+S"))
            .item(MenuItem::new("Project properties…", OpenProperties).shortcut("CTRL+P"))
            .separator()
            .item(MenuItem::new("Add tracks…", AddTracks).shortcut("CTRL+O"))
            .item(MenuItem::new("Add folder…", AddFolder))
            .separator()
            .item(MenuItem::new("Settings…", OpenSettings).shortcut("CTRL+,"))
            .item(MenuItem::new("Exit", Exit).shortcut("ALT+F4"));
        let edit = Menu::new("Edit")
            .item(MenuItem::new("Select all", SelectAll).shortcut("CTRL+A"))
            .separator();
        let edit = self.track_items(edit);
        let disc = Menu::new("Disc").item(
            MenuItem::new("Burn…", Burn)
                .shortcut("CTRL+B")
                .disabled_because(self.burn_reason().map(|r| r.to_string())),
        );
        let help = Menu::new("Help").item(MenuItem::new("About Burnarr…", About));
        vec![file, edit, disc, help]
    }

    /// Track details…, Move up and Move down, then Remove in red, each group
    /// apart: the end of the Edit menu and the whole track context menu.
    pub(super) fn track_items(&self, menu: Menu) -> Menu {
        let selected = self.selection();
        let move_item = |item: MenuItem, direction| {
            let blocked = self.project.move_blocked(&selected, direction);
            item.disabled_because(blocked.and_then(MoveBlocked::reason))
                .disabled(blocked.is_some())
        };
        let details = self.project.details_blocked(&selected);
        menu.item(
            MenuItem::new("Track details…", OpenTrackDetails)
                .shortcut("F2")
                .disabled_because(details.map(|reason| reason.to_string())),
        )
        .separator()
        .item(move_item(
            MenuItem::new("Move up", MoveUp).shortcut("ALT+↑"),
            Direction::Up,
        ))
        .item(move_item(
            MenuItem::new("Move down", MoveDown).shortcut("ALT+↓"),
            Direction::Down,
        ))
        .separator()
        .item(
            MenuItem::new("Remove", Remove)
                .shortcut("DEL")
                .danger()
                .disabled_because(selected.is_empty().then_some(SELECT_TO_REMOVE)),
        )
    }

    /// The track context menu, drawn while it's open and no modal is.
    pub(super) fn track_menu(&self, window: &Window) -> Option<ContextMenu> {
        (!self.modal_open(window))
            .then(|| ContextMenu::new(self.track_menu.clone(), self.track_menu_items()))
    }

    /// The track context menu: Preview (Pause preview while the
    /// right-clicked row previews) on its own, then the track items.
    pub(super) fn track_menu_items(&self) -> Menu {
        let track = self.menu_track.and_then(|id| self.project.track(id));
        let playing = self
            .menu_track
            .is_some_and(|id| self.preview_look(id) == PreviewLook::Playing);
        let label = if playing { PAUSE_PREVIEW } else { "Preview" };
        let reason = track.and_then(|t| match t.read_state() {
            ReadState::Reading => Some(STILL_READING),
            ReadState::Error(ReadError::Missing) => Some(FILE_NOT_FOUND),
            ReadState::Error(ReadError::Unreadable) => Some(CANT_READ),
            ReadState::Ready(_) => None,
        });
        let item = MenuItem::new(label, PreviewMenuTrack)
            .shortcut("SPACE")
            .disabled_because(reason)
            .disabled(!track.is_some_and(previewable));
        self.track_items(Menu::new("Track").item(item).separator())
    }

    /// A row was right-clicked: an unselected row becomes the only
    /// selected one, then the context menu opens at the pointer.
    pub(super) fn open_track_menu(
        &mut self,
        id: TrackId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selection.is_selected(id) {
            self.selection.click(id);
        }
        self.menu_track = Some(id);
        // Items run from the main window once the menu closes.
        window.focus(&self.focus, cx);
        self.track_menu
            .update(cx, |menu, cx| menu.open_at(position, window, cx));
        // The menu took focus; the window mustn't take it back.
        window.prevent_default();
        cx.notify();
    }

    /// Registers the menus' own actions on the window's root.
    pub(super) fn menu_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, action: &OpenMenu, window, cx| {
            this.menu_bar
                .update(cx, |menu, cx| menu.open_menu(action.0, true, window, cx))
        }))
        .on_action(cx.listener(|this, _: &FocusMenuBar, window, cx| {
            this.menu_bar
                .update(cx, |menu, cx| menu.focus_bar(window, cx))
        }))
        .on_action(cx.listener(|this, _: &Exit, window, cx| this.close(window, cx)))
        // Burn… and Ctrl+B open the Burn dialog, unless Burn is off.
        .on_action(cx.listener(|this, _: &Burn, window, cx| this.open_burn_dialog(window, cx)))
        .on_action(cx.listener(|this, _: &About, window, cx| this.open_about(window, cx)))
        .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
        .on_action(
            cx.listener(|this, _: &OpenProperties, window, cx| this.open_properties(window, cx)),
        )
        .on_action(cx.listener(|this, _: &OpenTrackDetails, window, cx| {
            // On a focused footer button Enter presses it.
            if this.footer_has_focus(window) {
                cx.propagate();
                return;
            }
            this.open_track_details(window, cx)
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;

    use burnarr_ui::MenuEntry;
    use gpui::{Entity, Modifiers, MouseButton, Task, TestAppContext, VisualTestContext};

    use super::super::test_support::{click, leak, open_window_with, shown};
    use super::super::{ReadTrack, TrackIo};
    use super::*;

    /// Opens the window with tracks "1.wav".."n.wav" added, all still
    /// reading, the way the app sets up its keys and prompts.
    fn with_tracks(
        cx: &mut TestAppContext,
        n: usize,
    ) -> (Entity<MainWindow>, &mut VisualTestContext) {
        let paths: Vec<PathBuf> = (1..=n)
            .map(|i| PathBuf::from(format!("D:/{i}.wav")))
            .collect();
        let never: ReadTrack =
            Rc::new(|_, cx| cx.background_executor().spawn(std::future::pending()));
        let io = TrackIo {
            pick_tracks: Rc::new(move |_, _| Task::ready(Some(paths.clone()))),
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: never,
        };
        let (view, cx) = open_window_with(cx, io, |window| window);
        if n > 0 {
            cx.simulate_keystrokes("ctrl-o");
        }
        cx.run_until_parked();
        (view, cx)
    }

    /// The selected tracks' numbers, in list order.
    fn selected(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<usize> {
        view.read_with(cx, |this, _| {
            let order = this.order();
            this.selection()
                .iter()
                .map(|id| order.iter().position(|o| o == id).unwrap() + 1)
                .collect()
        })
    }

    fn files(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, _| {
            this.project()
                .tracks()
                .iter()
                .map(|t| t.file_name().to_owned())
                .collect()
        })
    }

    fn right_click_row(cx: &mut VisualTestContext, ix: usize) {
        let row = cx.debug_bounds(leak(format!("track-row-{ix}"))).unwrap();
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    /// Each item as "Label SHORTCUT", a separator as "--".
    fn written(menu: &Menu) -> Vec<String> {
        menu.entries()
            .iter()
            .map(|entry| match entry {
                MenuEntry::Separator => "--".to_owned(),
                MenuEntry::Item(item) => match item.shortcut_text() {
                    Some(keys) => format!("{} {keys}", item.label()),
                    None => item.label().to_string(),
                },
            })
            .collect()
    }

    /// The reason written under the item `label` in menu `title`, if any.
    fn reason(
        view: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        title: &str,
        label: &str,
    ) -> Option<String> {
        item(view, cx, title, label)
            .disabled_reason()
            .map(|r| r.to_string())
    }

    /// The item `label` in menu `title`.
    fn item(
        view: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        title: &str,
        label: &str,
    ) -> MenuItem {
        view.read_with(cx, |this, _| {
            let menus = this.menus();
            let menu = menus.iter().find(|m| m.title() == title).unwrap();
            menu.entries()
                .iter()
                .find_map(|entry| match entry {
                    MenuEntry::Item(item) if item.label() == label => Some(item.clone()),
                    _ => None,
                })
                .unwrap()
        })
    }

    #[gpui::test]
    fn the_menus_hold_the_specs_items_and_shortcuts(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 0);
        let menus = view.read_with(cx, |this, _| this.menus());
        let titles: Vec<_> = menus.iter().map(|m| m.title().to_string()).collect();
        assert_eq!(titles, ["File", "Edit", "Disc", "Help"]);
        assert_eq!(
            written(&menus[0]),
            [
                "New project CTRL+N",
                "Open project… CTRL+SHIFT+O",
                "--",
                "Save CTRL+S",
                "Save as… CTRL+SHIFT+S",
                "Project properties… CTRL+P",
                "--",
                "Add tracks… CTRL+O",
                "Add folder…",
                "--",
                "Settings… CTRL+,",
                "Exit ALT+F4",
            ]
        );
        assert_eq!(
            written(&menus[1]),
            [
                "Select all CTRL+A",
                "--",
                "Track details… F2",
                "--",
                "Move up ALT+↑",
                "Move down ALT+↓",
                "--",
                "Remove DEL"
            ]
        );
        assert_eq!(written(&menus[2]), ["Burn… CTRL+B"]);
        assert_eq!(written(&menus[3]), ["About Burnarr…"]);
        let remove = match menus[1].entries().last() {
            Some(MenuEntry::Item(item)) => item.is_danger(),
            _ => false,
        };
        assert!(remove, "Remove is red");
    }

    #[gpui::test]
    fn items_that_are_off_say_why(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 0);
        assert_eq!(
            reason(&view, cx, "Edit", "Move up").as_deref(),
            Some("Select tracks to move")
        );
        assert_eq!(
            reason(&view, cx, "Edit", "Remove").as_deref(),
            Some("Select tracks to remove")
        );
        assert_eq!(
            reason(&view, cx, "Edit", "Track details…").as_deref(),
            Some("Select one track to edit")
        );
        assert_eq!(
            reason(&view, cx, "Disc", "Burn…").as_deref(),
            Some("Add tracks to burn")
        );
        assert_eq!(reason(&view, cx, "Edit", "Select all"), None);

        cx.simulate_keystrokes("alt-e");
        assert!(shown(cx, "menu-reason-Move up"));
        assert!(shown(cx, "menu-reason-Remove"));
        assert!(!shown(cx, "menu-reason-Select all"));
    }

    #[gpui::test]
    fn a_move_at_the_edge_is_off_without_a_reason(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        cx.simulate_keystrokes("home");
        assert!(item(&view, cx, "Edit", "Move up").is_disabled());
        assert_eq!(reason(&view, cx, "Edit", "Move up"), None);
        assert!(!item(&view, cx, "Edit", "Move down").is_disabled());
        cx.simulate_keystrokes("end");
        assert!(!item(&view, cx, "Edit", "Move up").is_disabled());
        assert!(item(&view, cx, "Edit", "Move down").is_disabled());
        assert_eq!(reason(&view, cx, "Edit", "Move down"), None);
        assert_eq!(reason(&view, cx, "Edit", "Remove"), None);
    }

    #[gpui::test]
    fn track_details_says_why_it_is_off(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 2);
        let why = |cx: &mut VisualTestContext| reason(&view, cx, "Edit", "Track details…");
        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(selected(&view, cx), [1, 2]);
        assert_eq!(why(cx).as_deref(), Some("Select one track to edit"));
        cx.simulate_keystrokes("home");
        assert_eq!(why(cx).as_deref(), Some("Still reading this track"));
        view.update(cx, |this, _| {
            let id = this.order()[0];
            let missing = burnarr_project::ReadState::Error(burnarr_project::ReadError::Missing);
            this.project.set_read_state(id, missing);
        });
        assert_eq!(why(cx), None, "an error row can be edited");
    }

    #[gpui::test]
    fn alt_letters_open_the_menus_and_enter_runs_the_highlighted_item(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        cx.simulate_keystrokes("home");
        assert_eq!(selected(&view, cx), [1]);

        for (keys, title) in [
            ("alt-f", "File"),
            ("alt-e", "Edit"),
            ("alt-d", "Disc"),
            ("alt-h", "Help"),
        ] {
            cx.simulate_keystrokes(keys);
            assert!(
                shown(cx, format!("menu-open-{title}")),
                "{keys} opens {title}"
            );
            cx.simulate_keystrokes("escape");
            assert!(!shown(cx, format!("menu-open-{title}")));
        }

        // Edit's first item is Select all.
        cx.simulate_keystrokes("alt-e enter");
        cx.run_until_parked();
        assert_eq!(selected(&view, cx), [1, 2, 3]);
        assert!(!shown(cx, "menu-open-Edit"));
        // Focus is back on the list, so its keys work again.
        cx.simulate_keystrokes("home");
        assert_eq!(selected(&view, cx), [1]);
    }

    #[gpui::test]
    fn f10_focuses_file_and_the_arrows_move_between_menus(cx: &mut TestAppContext) {
        let (_view, cx) = with_tracks(cx, 0);
        cx.simulate_keystrokes("f10");
        assert!(!shown(cx, "menu-open-File"));
        cx.simulate_keystrokes("enter");
        assert!(shown(cx, "menu-open-File"));
        cx.simulate_keystrokes("right");
        assert!(shown(cx, "menu-open-Edit"));
        cx.simulate_keystrokes("left left");
        assert!(shown(cx, "menu-open-Help"));
    }

    #[gpui::test]
    fn clicking_an_item_runs_it(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        cx.simulate_keystrokes("end");
        click(cx, "menu-Edit");
        click(cx, "menu-item-Move up");
        assert_eq!(files(&view, cx), ["1.wav", "3.wav", "2.wav"]);
    }

    #[gpui::test]
    fn right_clicking_an_unselected_row_selects_only_it_and_opens_the_track_menu(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = with_tracks(cx, 4);
        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(selected(&view, cx), [1, 2, 3, 4]);
        right_click_row(cx, 1);
        assert!(shown(cx, "menu-open-Track"), "the track menu opens");
        assert_eq!(
            selected(&view, cx),
            [1, 2, 3, 4],
            "a selected row keeps the selection"
        );
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "menu-open-Track"));

        cx.simulate_keystrokes("home");
        right_click_row(cx, 2);
        assert_eq!(
            selected(&view, cx),
            [3],
            "an unselected row is selected alone"
        );
        let menu = view.read_with(cx, |this, _| this.track_items(Menu::new("Track")));
        assert_eq!(
            written(&menu),
            [
                "Track details… F2",
                "--",
                "Move up ALT+↑",
                "Move down ALT+↓",
                "--",
                "Remove DEL"
            ]
        );

        click(cx, "menu-item-Remove");
        assert_eq!(files(&view, cx), ["1.wav", "2.wav", "4.wav"]);
        assert!(!shown(cx, "menu-open-Track"));
    }

    #[gpui::test]
    fn exit_asks_to_save_changes_first(cx: &mut TestAppContext) {
        let (_view, cx) = with_tracks(cx, 1);
        click(cx, "menu-File");
        click(cx, "menu-item-Exit");
        assert!(cx.update(|window, _| window.has_active_prompt()));
        assert!(shown(cx, "prompt: Save changes to Untitled?"));
    }

    fn open_about(cx: &mut VisualTestContext) {
        click(cx, "menu-Help");
        click(cx, "menu-item-About Burnarr…");
    }

    #[gpui::test]
    fn help_about_shows_the_wordmark_version_and_notices_until_close(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 2);
        open_about(cx);
        assert!(shown(cx, "about-dialog"));
        assert!(shown(cx, "about-wordmark"));
        assert!(shown(
            cx,
            format!("about-version: Version {}", env!("CARGO_PKG_VERSION"))
        ));
        // The well starts with Burnarr's own licence.
        assert!(shown(cx, "about-notice: Burnarr"));

        click(cx, "about-close");
        assert!(!shown(cx, "about-dialog"));
        // Focus is back on the list.
        cx.simulate_keystrokes("home");
        assert_eq!(selected(&view, cx), [1]);
    }

    #[gpui::test]
    fn escape_closes_about(cx: &mut TestAppContext) {
        let (_view, cx) = with_tracks(cx, 0);
        cx.simulate_keystrokes("alt-h enter");
        assert!(shown(cx, "about-dialog"));
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "about-dialog"));
    }

    #[gpui::test]
    fn menus_and_shortcuts_are_inert_while_about_is_open(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 2);
        cx.simulate_keystrokes("home");
        open_about(cx);
        cx.simulate_keystrokes("alt-f");
        assert!(!shown(cx, "menu-open-File"));
        click(cx, "menu-Edit");
        assert!(!shown(cx, "menu-open-Edit"));
        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(selected(&view, cx), [1]);
        assert!(shown(cx, "about-dialog"));
    }

    #[gpui::test]
    fn menus_and_shortcuts_are_inert_while_a_prompt_is_open(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 2);
        cx.simulate_keystrokes("home ctrl-n");
        cx.run_until_parked();
        assert!(cx.update(|window, _| window.has_active_prompt()));

        cx.simulate_keystrokes("alt-f");
        assert!(!shown(cx, "menu-open-File"));
        click(cx, "menu-Edit");
        assert!(!shown(cx, "menu-open-Edit"));
        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(selected(&view, cx), [1]);
    }

    /// Drags "dropped.wav" in from Explorer over the middle of the window:
    /// returns whether the dropzone lit, then drops it.
    fn drag_and_drop_a_file(cx: &mut VisualTestContext) -> bool {
        let position = gpui::point(gpui::px(640.), gpui::px(400.));
        cx.simulate_event(gpui::FileDropEvent::Entered {
            position,
            paths: gpui::ExternalPaths([PathBuf::from("D:/dropped.wav")].into_iter().collect()),
        });
        let lit = shown(cx, "dropzone-lit");
        cx.simulate_event(gpui::FileDropEvent::Submit { position });
        cx.run_until_parked();
        lit
    }

    #[gpui::test]
    fn files_dropped_while_about_is_open_are_ignored(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 1);
        open_about(cx);

        assert!(!drag_and_drop_a_file(cx), "the dropzone stays dark");

        assert_eq!(files(&view, cx), ["1.wav"]);
        assert!(shown(cx, "about-dialog"));
    }

    #[gpui::test]
    fn files_dropped_while_a_prompt_is_open_are_ignored(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 1);
        cx.simulate_keystrokes("ctrl-n");
        cx.run_until_parked();

        assert!(!drag_and_drop_a_file(cx), "the dropzone stays dark");

        assert_eq!(files(&view, cx), ["1.wav"]);
        assert!(cx.update(|window, _| window.has_active_prompt()));
    }

    #[gpui::test]
    fn files_drop_once_the_modal_has_closed(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 1);
        open_about(cx);
        cx.simulate_keystrokes("escape");

        assert!(drag_and_drop_a_file(cx));

        assert_eq!(files(&view, cx), ["1.wav", "dropped.wav"]);
    }
}
