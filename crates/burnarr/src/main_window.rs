//! The main window: the project's header and its track list.

use std::path::PathBuf;
use std::rc::Rc;

mod burn;
mod deck;
mod menus;
mod preview;
mod project_file;
mod properties;
mod settings;
#[cfg(test)]
mod test_support;
mod track_details;
mod update;

pub use burn::BurnSetup;
pub use project_file::ProjectIo;

use burnarr_audio::Gathered;
use burnarr_project::{
    BurnBlocked, Capacity, CapacityLevel, Direction, GapMode, MAX_TRACKS, Mode, MoveBlocked, Nav,
    Problem, Project, ReadState, Selection, Track, TrackId, layout,
};
use burnarr_ui::{
    Alert, BurnButton, Button, Icon, IconButton, MenuState, Meter, MeterState, PreviewButton,
    PreviewLook, Scrollbar, ToolbarGroup, TrackedText, WindowFrame,
    tokens::{color, focus, font, glow, opacity, radius, size, space, typography},
};
use gpui::{
    App, Bounds, ClickEvent, Context, DispatchPhase, DragMoveEvent, Entity, ExternalPaths,
    FileDropEvent, FocusHandle, Focusable, FontWeight, IntoElement, KeyBinding, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, Render, Role, ScrollHandle, SharedString,
    Subscription, Task, Window, actions, canvas, div, prelude::*, px, relative, svg,
};

use crate::skipped::skipped_message;

actions!(
    burnarr,
    [
        AddTracks,
        AddFolder,
        MoveUp,
        MoveDown,
        Remove,
        SelectAll,
        SelectPrevious,
        SelectNext,
        SelectFirst,
        SelectLast,
        ExtendUp,
        ExtendDown,
        FocusPrevious,
        FocusNext,
        ToggleFocused,
    ]
);

/// The main window's keyboard shortcuts.
pub fn bind_keys(cx: &mut App) {
    let list = Some("MainWindow");
    let bindings = [
        secondary("secondary-o", AddTracks, None, cx),
        KeyBinding::new("alt-up", MoveUp, list),
        KeyBinding::new("alt-down", MoveDown, list),
        KeyBinding::new("delete", Remove, list),
        KeyBinding::new("backspace", Remove, list),
        secondary("secondary-a", SelectAll, list, cx),
        KeyBinding::new("up", SelectPrevious, list),
        KeyBinding::new("down", SelectNext, list),
        KeyBinding::new("home", SelectFirst, list),
        KeyBinding::new("end", SelectLast, list),
        KeyBinding::new("shift-up", ExtendUp, list),
        KeyBinding::new("shift-down", ExtendDown, list),
        secondary("secondary-up", FocusPrevious, list, cx),
        secondary("secondary-down", FocusNext, list, cx),
        secondary("secondary-space", ToggleFocused, list, cx),
    ];
    cx.bind_keys(bindings);
    project_file::bind_keys(cx);
    settings::bind_keys(cx);
    properties::bind_keys(cx);
    track_details::bind_keys(cx);
    menus::bind_keys(cx);
    preview::bind_keys(cx);
    deck::bind_keys(cx);
}

/// A binding whose `secondary-` modifier is Ctrl on Windows and Linux and
/// Cmd on macOS, as patterns.md "Keyboard" says.
pub(crate) fn secondary<A: gpui::Action>(
    keys: &str,
    action: A,
    context: Option<&str>,
    cx: &App,
) -> KeyBinding {
    let context = context.map(|context| {
        std::rc::Rc::new(gpui::KeyBindingContextPredicate::parse(context).expect("a valid context"))
    });
    KeyBinding::load(keys, Box::new(action), context, false, None, cx).expect("a valid shortcut")
}

/// Opens the file dialog for Add tracks; resolves to the chosen files, or
/// `None` if the user cancelled.
pub type PickTracks = Rc<dyn Fn(&mut Window, &mut App) -> Task<Option<Vec<PathBuf>>>>;
/// Opens the folder dialog for Add folder; resolves to the chosen folder, or
/// `None` if the user cancelled.
pub type PickFolder = Rc<dyn Fn(&mut Window, &mut App) -> Task<Option<PathBuf>>>;
/// Reads one track's file off the UI thread.
pub type ReadTrack = Rc<dyn Fn(PathBuf, &mut App) -> Task<ReadState>>;

/// How the main window reaches the file system: swapped for fakes in tests.
#[derive(Clone)]
pub struct TrackIo {
    pub pick_tracks: PickTracks,
    pub pick_folder: PickFolder,
    pub read_track: ReadTrack,
}

pub struct MainWindow {
    project: Project,
    selection: Selection,
    /// Where dragged rows would land: the gap before row `n` (the row
    /// count is the end), or `None` while the drag is outside the list.
    drop_gap: Option<usize>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    io: TrackIo,
    /// The project's `.burn` file, once saved or opened.
    file: Option<PathBuf>,
    project_io: ProjectIo,
    /// Counts the projects this window has held, so a read started for a
    /// replaced project is ignored.
    generation: u64,
    /// The paths of files being dragged in from Explorer, until they're
    /// dropped or leave the window.
    incoming: Option<Vec<PathBuf>>,
    /// The last add's warning about files that weren't audio.
    skipped: Option<SharedString>,
    burn_setup: BurnSetup,
    /// The Burn dialog, while it's open. It owns the burn and its cache.
    burn_dialog: Option<gpui::Entity<crate::burn_dialog::BurnDialog>>,
    /// The burn as Windows sees it: shutdown block, keep-awake, taskbar.
    desktop: burnarr_burn::Desktop,
    /// Stop and close was chosen: the window closes once the drive stops.
    close_after_burn: bool,
    /// The drive of a burn the last run of burnarr was cut off in, until
    /// its alert is dismissed.
    interrupted: Option<SharedString>,
    /// The title bar's menus.
    menu_bar: Entity<MenuState>,
    /// The right-click menu on a track row.
    track_menu: Entity<MenuState>,
    /// The row the track menu was opened on, for its Preview item.
    menu_track: Option<TrackId>,
    /// The preview, what plays it (the system's output, or a fake in
    /// tests) and why the last one failed.
    previews: preview::Previews,
    /// The deck's button and scrubber and the Burn button, in the Tab
    /// order after the list.
    deck_focus: FocusHandle,
    scrubber_focus: FocusHandle,
    burn_focus: FocusHandle,
    /// The About dialog, while it's open.
    about: Option<Entity<crate::about::AboutDialog>>,
    /// The user's Settings, read at startup.
    settings: crate::settings::Settings,
    settings_io: crate::settings::SettingsIo,
    /// The Settings dialog, while it's open.
    settings_dialog: Option<Entity<crate::settings_dialog::SettingsDialog>>,
    /// The Project properties dialog, while it's open.
    properties_dialog: Option<Entity<crate::properties_dialog::PropertiesDialog>>,
    /// The Track details dialog, while it's open.
    track_details_dialog: Option<Entity<crate::track_details_dialog::TrackDetailsDialog>>,
    updates: update::UpdateChecks,
    /// An Update found at startup, waiting for the open modal to close.
    pending_update: Option<burnarr_update::Release>,
    /// What the last check that worked found, for the title bar.
    last_check: Option<burnarr_update::Outcome>,
    _activation: Subscription,
}

impl MainWindow {
    pub fn new(io: TrackIo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Getting focus back reads missing and unreadable files again, so
        // restoring a file in Explorer fixes its row.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.read_problem_files_again(cx);
            }
        });
        // Every way of closing the window asks about unsaved changes first.
        let settings_io = crate::settings_io::settings_io();
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |this, cx| this.should_close(window, cx))
                .unwrap_or(true)
        });
        Self {
            project: Project::new(),
            selection: Selection::new(),
            drop_gap: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            io,
            file: None,
            project_io: crate::project_io::project_io(),
            generation: 0,
            incoming: None,
            skipped: None,
            burn_setup: BurnSetup::system(),
            burn_dialog: None,
            desktop: burn::desktop(window),
            close_after_burn: false,
            interrupted: None,
            menu_bar: cx.new(MenuState::new),
            track_menu: cx.new(MenuState::new),
            menu_track: None,
            previews: preview::Previews::new(),
            deck_focus: cx.focus_handle(),
            scrubber_focus: cx.focus_handle(),
            burn_focus: cx.focus_handle(),
            about: None,
            settings: crate::settings::Settings::load(&settings_io),
            settings_io,
            settings_dialog: None,
            properties_dialog: None,
            track_details_dialog: None,
            updates: update::UpdateChecks::system(),
            pending_update: None,
            last_check: None,
            _activation: activation,
        }
    }

    #[cfg(test)]
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The selected tracks, in list order.
    pub fn selection(&self) -> Vec<TrackId> {
        self.selection.in_order(&self.order())
    }

    fn order(&self) -> Vec<TrackId> {
        self.project.tracks().iter().map(Track::id).collect()
    }

    /// The reason written beside the toolbar while moving is off: only with
    /// nothing selected, which is the same for both directions.
    fn move_reason(&self) -> Option<&'static str> {
        self.project
            .move_blocked(&self.selection(), Direction::Up)
            .and_then(MoveBlocked::reason)
    }

    /// Move up, Move down, Alt+↑ and Alt+↓. The selection follows the
    /// tracks, since it holds their ids.
    fn move_selected(&mut self, direction: Direction, cx: &mut Context<Self>) {
        if self.project.move_tracks(&self.selection(), direction) {
            self.scroll_to_focus();
            cx.notify();
        }
    }

    /// Remove, Delete and Backspace: never confirms, never touches files.
    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.project.remove(&self.selection()) {
            self.keep_preview_valid(cx);
            self.selection.select_after_remove(&self.order(), first);
            self.scroll_to_focus();
            cx.notify();
        }
    }

    fn navigate(&mut self, nav: Nav, mode: Mode, cx: &mut Context<Self>) {
        self.selection.navigate(&self.order(), nav, mode);
        self.scroll_to_focus();
        cx.notify();
    }

    fn scroll_to_focus(&self) {
        let focus = self.selection.focus();
        if let Some(ix) = self
            .project
            .tracks()
            .iter()
            .position(|t| Some(t.id()) == focus)
        {
            self.scroll.scroll_to_item(ix);
        }
    }

    /// Registers the track list's keyboard actions on the window's root.
    fn list_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_selected(Direction::Up, cx)))
            .on_action(
                cx.listener(|this, _: &MoveDown, _, cx| this.move_selected(Direction::Down, cx)),
            )
            .on_action(cx.listener(|this, _: &Remove, _, cx| this.remove_selected(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.selection.select_all(&this.order());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFocused, _, cx| {
                this.selection.toggle_focused();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                this.navigate(Nav::Previous, Mode::Select, cx)
            }))
            .on_action(
                cx.listener(|this, _: &SelectNext, _, cx| {
                    this.navigate(Nav::Next, Mode::Select, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| {
                this.navigate(Nav::First, Mode::Select, cx)
            }))
            .on_action(
                cx.listener(|this, _: &SelectLast, _, cx| {
                    this.navigate(Nav::Last, Mode::Select, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ExtendUp, _, cx| {
                this.navigate(Nav::Previous, Mode::Extend, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ExtendDown, _, cx| {
                    this.navigate(Nav::Next, Mode::Extend, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &FocusPrevious, _, cx| {
                this.navigate(Nav::Previous, Mode::FocusOnly, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusNext, _, cx| {
                this.navigate(Nav::Next, Mode::FocusOnly, cx)
            }))
    }

    /// A row clicked with or without Ctrl or Shift. A plain double-click
    /// opens Track details.
    fn click_row(
        &mut self,
        id: TrackId,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        if modifiers.shift {
            self.selection.extend_to(&self.order(), id);
        } else if modifiers.control {
            self.selection.toggle(id);
        } else {
            self.selection.click(id);
            if event.click_count() == 2 {
                self.open_track_details(window, cx);
            }
        }
        cx.notify();
    }

    /// A row starts being dragged. An unselected row becomes the selection
    /// first, so it's dragged alone; so does any row while every track is
    /// selected (as after adding to a new project), since the whole list
    /// moved as one block would land where it was. Returns what the lifted
    /// row shows.
    fn start_drag(&mut self, id: TrackId, cx: &mut Context<Self>) -> LiftedRow {
        let everything = self.selection().len() == self.project.tracks().len();
        if !self.selection.is_selected(id) || everything {
            self.selection.click(id);
        }
        self.drop_gap = None;
        cx.notify();
        let ix = self.project.tracks().iter().position(|t| t.id() == id);
        LiftedRow {
            number: ix.map(|ix| format!("{:02}", ix + 1)).unwrap_or_default(),
            title: ix
                .map(|ix| self.project.tracks()[ix].title().to_owned())
                .unwrap_or_default(),
            artist: ix
                .and_then(|ix| self.project.track_artist(&self.project.tracks()[ix]))
                .map(str::to_owned),
            length: ix
                .map(|ix| self.project.tracks()[ix].length_text())
                .unwrap_or_default(),
            count: self.selection().len(),
            width: self.scroll.bounds().size.width,
        }
    }

    /// The drag moved, as seen by the list's panel, which hears it before
    /// any row: outside the panel there's no drop line; inside, the rows
    /// that follow count themselves in with [`Self::drag_passed_row`].
    fn drag_over_panel(
        &mut self,
        position: Point<Pixels>,
        panel: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.set_drop_gap(panel.contains(&position).then_some(0), cx);
    }

    /// The drag moved, as seen by one row: if the cursor is past the row's
    /// middle, the drop line goes below it.
    fn drag_passed_row(
        &mut self,
        position: Point<Pixels>,
        row: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(gap) = self.drop_gap
            && position.y >= row.center().y
        {
            self.set_drop_gap(Some(gap + 1), cx);
        }
    }

    fn set_drop_gap(&mut self, gap: Option<usize>, cx: &mut Context<Self>) {
        if self.drop_gap != gap {
            self.drop_gap = gap;
            cx.notify();
        }
    }

    /// Dragged rows were let go over the list: they land as one block at
    /// the drop line, in their list order. The dragged tracks are the
    /// selection, since [`Self::start_drag`] made sure the grabbed row is in it.
    fn drop_tracks(&mut self, cx: &mut Context<Self>) {
        if let Some(gap) = self.drop_gap.take() {
            self.project.move_to(&self.selection(), gap);
            self.scroll_to_focus();
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn skipped_warning(&self) -> Option<&str> {
        self.skipped.as_deref()
    }

    /// Add tracks… and Ctrl+O: picks files, then adds them.
    fn add_tracks(&mut self, _: &AddTracks, window: &mut Window, cx: &mut Context<Self>) {
        let picked = (self.io.pick_tracks)(window, cx);
        cx.spawn(async move |this, cx| {
            if let Some(paths) = picked.await {
                this.update(cx, |this, cx| this.add_paths(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Add folder…: picks one folder, then adds the audio found in it.
    fn add_folder(&mut self, _: &AddFolder, window: &mut Window, cx: &mut Context<Self>) {
        let picked = (self.io.pick_folder)(window, cx);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = picked.await {
                this.update(cx, |this, cx| this.add_paths(vec![folder], cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Files dragged in from Explorer are over the window: remember them and
    /// light the dropzone.
    fn drag_files_over(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.incoming.is_none() {
            self.incoming = Some(event.drag(cx).paths().to_vec());
            cx.notify();
        }
    }

    /// The files left the window without being dropped.
    fn drag_files_out(&mut self, _: &FileDropEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.incoming.take().is_some() {
            cx.notify();
        }
    }

    /// The mouse button came up: if files were being dragged in, they were
    /// dropped, anywhere on the window, and are added like Add tracks. Under
    /// a modal (a prompt, About, the Burn dialog) the project doesn't
    /// change, so the drop is ignored.
    fn drop_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(paths) = self.incoming.take()
            && !self.modal_open(window)
        {
            self.add_paths(paths, cx);
            cx.notify();
        }
    }

    /// Whether files from Explorer are being dragged over the window, where
    /// they can be dropped: not under a modal.
    fn files_over(&self, window: &Window, cx: &App) -> bool {
        self.incoming.is_some() && cx.has_active_drag() && !self.modal_open(window)
    }

    /// One add: searches folders among `paths` off the UI thread, then adds
    /// the audio files found.
    fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let gathered = cx
            .background_executor()
            .spawn(async move { burnarr_audio::gather(paths) });
        cx.spawn(async move |this, cx| {
            let gathered = gathered.await;
            this.update(cx, |this, cx| this.add_gathered(gathered, cx))
                .ok();
        })
        .detach();
    }

    /// Appends the audio files to the project, selects them, scrolls them
    /// into view and starts reading each one.
    /// Each add replaces the last add's warning about skipped files.
    fn add_gathered(&mut self, gathered: Gathered, cx: &mut Context<Self>) {
        // An add that was still searching folders when Burn was pressed
        // doesn't land while the dialog is open.
        if self.is_locked() {
            return;
        }
        self.skipped = skipped_message(&gathered.skipped).map(SharedString::from);
        cx.notify();
        let first_new = self.project.tracks().len();
        let added = self.project.add(gathered.audio);
        if added.is_empty() {
            return;
        }
        self.scroll.scroll_to_top_of_item(first_new);
        for (offset, &id) in added.iter().enumerate() {
            let path = self.project.tracks()[first_new + offset].path().to_owned();
            self.read(id, path, cx);
        }
        self.selection.set(added);
        cx.notify();
    }

    fn dismiss_skipped(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.skipped = None;
        cx.notify();
    }

    /// Reads one track's file in the background and records what it found.
    fn read(&mut self, id: TrackId, path: PathBuf, cx: &mut Context<Self>) {
        let read = (self.io.read_track)(path, cx);
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let state = read.await;
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.set_read_state(id, state, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Records what reading a track's file found. A file gone missing
    /// stops its preview.
    fn set_read_state(&mut self, id: TrackId, state: ReadState, cx: &mut Context<Self>) {
        if self.project.set_read_state(id, state) {
            self.keep_preview_valid(cx);
            self.refresh_track_details(cx);
            cx.notify();
        }
    }

    /// Reads the files of missing and unreadable tracks again. Their rows
    /// keep showing the problem until the new read finishes.
    fn read_problem_files_again(&mut self, cx: &mut Context<Self>) {
        if self.is_locked() {
            return;
        }
        let again: Vec<(TrackId, PathBuf)> = self
            .project
            .tracks()
            .iter()
            .filter(|track| track.problem().is_some_and(Problem::read_again_on_focus))
            .map(|track| (track.id(), track.path().to_owned()))
            .collect();
        for (id, path) in again {
            self.read(id, path, cx);
        }
    }

    /// Why Burn is off, if it is. The Burn button writes it beside itself.
    pub fn burn_reason(&self) -> Option<BurnBlocked> {
        self.project.burn_blocked()
    }

    /// How much of the disc the tracks read so far fill.
    fn capacity(&self) -> Capacity {
        layout(&self.project).capacity()
    }
}

impl Focusable for MainWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A drag let go outside the list leaves no drop line behind.
        if !cx.has_active_drag() {
            self.drop_gap = None;
        }
        // An Update found while a modal was open shows once it closes.
        if self.pending_update.is_some() && !self.modal_open(window) {
            cx.defer_in(window, Self::show_pending_update);
        }
        let lit = self.files_over(window, cx);
        let empty = self.project.tracks().is_empty();
        let body = panel()
            .relative()
            // Registered before the rows' own listeners, so the panel hears
            // each row drag's move first (see `drag_over_panel`).
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedTracks>, _, cx| {
                    this.drag_over_panel(event.event.position, event.bounds, cx)
                }),
            )
            .on_drop(cx.listener(|this, _: &DraggedTracks, _, cx| this.drop_tracks(cx)))
            .when(empty && lit, |el| {
                el.debug_selector(|| "dropzone-lit".into())
                    .border_dashed()
                    .border_color(color::NEON_CYAN)
                    .child(drop_tint_overlay())
            })
            .map(|el| {
                if empty {
                    el.child(empty_state(cx))
                } else {
                    el.child(self.track_list(lit, window, cx))
                }
            });
        let root = div()
            .id("main-window")
            .key_context("MainWindow")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::add_tracks))
            .on_action(cx.listener(Self::add_folder))
            .on_drag_move(cx.listener(Self::drag_files_over))
            .on_file_drop_exit(cx.listener(Self::drag_files_out));
        let root = self.project_actions(root, cx);
        let root = self.menu_actions(root, cx);
        let root = self.preview_actions(root, cx);
        let root = self.deck_actions(root, cx);
        let frame = WindowFrame::new()
            .version(self.title_bar_version(window, cx))
            .document(self.document_name())
            .unsaved(self.project.is_changed())
            .document_button(self.save_button(window, cx))
            .close_disabled(self.is_stopping(cx))
            .menu_bar(self.menu_bar(window));
        let content = self
            .list_actions(root, cx)
            .relative()
            .size_full()
            .child(drop_catcher(cx))
            .children(self.track_menu(window))
            .child(
                frame.child(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .child(self.header(cx))
                        .child(
                            // `.window__body`: 0 28px; the panel fills it.
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .px(px(28.))
                                .pb(px(20.))
                                .gap(space::S3)
                                // Alerts sit at the top of the body, the error
                                // alert first. It can't be dismissed: it goes
                                // when the last error row is fixed or removed.
                                .when_some(self.project.problem_alert(), |el, text| {
                                    el.child(
                                        div()
                                            .debug_selector(|| "problem-alert".into())
                                            .flex_none()
                                            .child(Alert::error(text)),
                                    )
                                })
                                // Then a burn the last run was cut off in.
                                .children(self.interrupted_alert(cx))
                                // Then the last add's skipped files, which can
                                // be dismissed and are replaced by the next add.
                                .when_some(self.skipped.clone(), |el, text| {
                                    el.child(
                                        div()
                                            .debug_selector(|| "skipped-alert".into())
                                            .flex_none()
                                            .child(Alert::warn(text).on_dismiss(
                                                "dismiss-skipped",
                                                cx.listener(Self::dismiss_skipped),
                                            )),
                                    )
                                })
                                .child(body),
                        )
                        .child(self.footer(cx)),
                ),
            );
        // Dialogs sit beside the content, not inside it, so the content's
        // shortcuts can't reach them while they have focus.
        div()
            .relative()
            .size_full()
            .child(content)
            .children(self.about.clone())
            .children(self.settings_dialog.clone())
            .children(self.properties_dialog.clone())
            .children(self.track_details_dialog.clone())
            .children(self.burn_dialog.clone())
    }
}

/// Catches a drop of files from Explorer anywhere on the window.
///
/// GPUI's `on_drop` only fires on a hovered element, and GPUI treats nothing
/// as hovered after keyboard input until a real mouse move; a file drag from
/// Explorer doesn't count as one. So after Ctrl+O, say, `on_drop` would
/// ignore the drop. This listens to the mouse up itself, unconditionally,
/// and [`MainWindow::drop_files`] adds whatever `on_drag_move` saw coming.
fn drop_catcher(cx: &mut Context<MainWindow>) -> impl IntoElement {
    let view = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let view = view.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    view.update(cx, |this, cx| this.drop_files(window, cx)).ok();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

impl MainWindow {
    /// `.footerbar`, on one line: the preview deck, which takes the space
    /// left; the capacity meter, whose label shows the gap mode and opens
    /// Project properties; and at the right end the Burn button with the
    /// reason it's off written beside it. As the window narrows the deck's
    /// title cuts off first; once the deck is as narrow as it goes, the
    /// meter's label and Burn's reason give way.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S6)
            .px(px(28.))
            .py(px(20.))
            .bg(color::DENIM_900)
            .border_t_1()
            .border_color(color::DENIM_500)
            // Grows from nothing into the space left, but never narrower
            // than its button, readouts and 120px scrubber.
            .child(div().flex_1().child(self.deck(cx)))
            .child(capacity_meter(
                self.project.tracks().len(),
                self.project.gap_mode(),
                self.capacity(),
                cx,
            ))
            .child(burn(self.burn_reason(), &self.burn_focus, cx))
    }
}

/// The Burn button, and the reason it's off in small yellow text before it
/// (design rule 8). It opens the Burn dialog.
fn burn(
    reason: Option<BurnBlocked>,
    focus: &FocusHandle,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let reason: Option<SharedString> = reason.map(|r| r.to_string().into());
    div()
        .flex()
        .items_center()
        .gap(space::S3)
        .ml_auto()
        .when_some(reason.clone(), |el, reason| {
            el.child(
                typography::SMALL
                    .apply(div())
                    .debug_selector(|| "burn-reason".into())
                    .text_color(color::NEON_WARN)
                    // Wraps onto more lines in a narrow window.
                    .min_w(px(100.))
                    .max_w(px(240.))
                    .child(reason),
            )
        })
        .child(
            div().flex_none().child(
                BurnButton::new("burn")
                    .disabled_because(reason)
                    .focus(focus)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_burn_dialog(window, cx)
                    })),
            ),
        )
}

/// The capacity meter with its label and "used / 80:00" readout. The label
/// names the gap mode and opens Project properties; over 80:00 it says by
/// how much.
fn capacity_meter(
    tracks: usize,
    mode: GapMode,
    capacity: Capacity,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let state = match capacity.level() {
        CapacityLevel::Fits => MeterState::Ok,
        CapacityLevel::Tight => MeterState::Warn,
        CapacityLevel::Over => MeterState::Error,
    };
    let (disc, disc_color) = match capacity.over_by_text() {
        Some(over) => (format!(" · Over by {over}"), color::NEON_ERROR),
        None => (" · 80 min CD-R".to_owned(), color::TEXT_MUTED),
    };
    let mode = format!(" · {}", mode.name());
    let label = format!("{}{mode}{disc}", track_count_text(tracks));
    let label = div()
        .id("capacity-label")
        .debug_selector(|| "capacity-label".into())
        .min_w_0()
        .overflow_hidden()
        .cursor_pointer()
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_properties(window, cx)))
        .child(
            div()
                .debug_selector(move || format!("capacity-label: {label}"))
                .flex()
                .child(track_count(tracks))
                .child(TrackedText::new(mode, typography::LABEL).color(color::TEXT_MUTED))
                .child(TrackedText::new(disc, typography::LABEL).color(disc_color)),
        );
    let readout = TrackedText::new(
        format!("{} / 80:00", capacity.used_text()),
        burnarr_ui::TypeStyle {
            // The footer readout: VT323 at 26px.
            size: px(26.),
            line_height: 1.,
            ..typography::READOUT
        },
    )
    .color(state.color());
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        // As wide as its label and readout; in a narrow window the label
        // is cut short, never the readout.
        .min_w_0()
        .child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(space::S3)
                .child(label)
                .child(div().flex_none().child(readout)),
        )
        .child(Meter::new(capacity.fill(), state).tick(Capacity::TICK))
}

/// "1 track", "8 tracks".
fn track_count_text(tracks: usize) -> String {
    if tracks == 1 {
        "1 track".to_owned()
    } else {
        format!("{tracks} tracks")
    }
}

/// "N TRACKS", red past the 99-track limit.
fn track_count(tracks: usize) -> impl IntoElement {
    let count = track_count_text(tracks);
    let over = tracks > MAX_TRACKS;
    div()
        .when(over, |el| el.debug_selector(|| "track-count-over".into()))
        .child(TrackedText::new(count, typography::LABEL).color(if over {
            color::NEON_ERROR
        } else {
            color::TEXT_MUTED
        }))
}

fn add_tracks_button(id: &'static str, cx: &mut Context<MainWindow>) -> impl IntoElement {
    div().debug_selector(|| id.into()).child(
        Button::primary(id, "Add tracks…").icon(Icon::Add).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.add_tracks(&AddTracks, window, cx)),
        ),
    )
}

impl MainWindow {
    /// `.window__header`: what the window holds, and its actions.
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space::S4)
            .px(px(28.))
            .py(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        TrackedText::new("Audio CD project", typography::LABEL)
                            .color(color::TEXT_MUTED),
                    )
                    .child(self.header_title_row(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S3)
                    .child(add_tracks_button("add-tracks", cx))
                    .child(
                        div().debug_selector(|| "add-folder".into()).child(
                            Button::secondary("add-folder", "Add folder…")
                                .icon(Icon::Folder)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.add_folder(&AddFolder, window, cx)
                                })),
                        ),
                    )
                    .child(self.toolbar(cx)),
            )
    }

    /// The Album title (else the project's name) and the pencil that opens
    /// Project properties.
    fn header_title_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.header_title();
        let selector = format!("header-title: {title}");
        div()
            .flex()
            .items_center()
            .gap(space::S2)
            .min_w_0()
            .child(
                typography::TITLE
                    .apply(div())
                    .debug_selector(move || selector)
                    .min_w_0()
                    .child(title),
            )
            .child(
                IconButton::new("edit-properties", Icon::Edit, "Project properties").on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_properties(window, cx)
                    }),
                ),
            )
    }

    /// Move up, Move down and Remove, with "Select tracks to move" beside
    /// them when nothing is selected (design rule 8).
    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selection();
        let blocked = |direction| self.project.move_blocked(&selected, direction).is_some();
        let group = ToolbarGroup::new()
            .button(
                IconButton::new("move-up", Icon::Up, "Move selected tracks up")
                    .disabled(blocked(Direction::Up))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.move_selected(Direction::Up, cx)
                    })),
            )
            .button(
                IconButton::new("move-down", Icon::Down, "Move selected tracks down")
                    .disabled(blocked(Direction::Down))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.move_selected(Direction::Down, cx)
                    })),
            )
            .button(
                IconButton::new("remove", Icon::Remove, "Remove selected tracks")
                    .danger()
                    .disabled(selected.is_empty())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.remove_selected(cx))),
            );
        div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(group)
            .when_some(self.move_reason(), |el, reason| {
                el.child(
                    typography::SMALL
                        .apply(div())
                        .text_color(color::TEXT_MUTED)
                        .whitespace_nowrap()
                        .child(reason),
                )
            })
    }
}

/// `.panel`: the surface the track list and the empty state sit on.
fn panel() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .bg(color::DENIM_800)
        .border_1()
        .border_color(color::DENIM_500)
        .rounded(radius::MD)
        .p(px(14.))
}

/// The `.dropzone.is-over` fill: cyan at 6%.
fn drop_tint() -> gpui::Rgba {
    gpui::Rgba {
        a: 0.06,
        ..color::NEON_CYAN
    }
}

/// The `.track-row.is-playing` fill: magenta at 8%.
fn play_tint() -> gpui::Rgba {
    gpui::Rgba {
        a: 0.08,
        ..color::NEON_PLAY
    }
}

/// `.dropzone`, after the last row. `lit` while files are dragged over the
/// window (`.is-over`).
fn dropzone(lit: bool) -> impl IntoElement {
    div()
        .debug_selector(|| "dropzone".into())
        .when(lit, |el| el.debug_selector(|| "dropzone-lit".into()))
        .flex_none()
        .mt(px(10.))
        .p(space::S4)
        .border_1()
        .border_dashed()
        .border_color(color::DENIM_500)
        .rounded(radius::MD)
        .flex()
        .justify_center()
        .font_family(font::UI)
        .text_size(px(14.))
        .text_color(color::TEXT_DIM)
        .when(lit, |el| {
            el.border_color(color::NEON_CYAN)
                .text_color(color::NEON_CYAN)
                .bg(drop_tint())
        })
        .child("Drop audio files here · WAV, FLAC, MP3, OGG, AIFF")
}

/// A lit dropzone's fill, laid over a panel without hiding its own fill.
fn drop_tint_overlay() -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .rounded(radius::MD)
        .bg(drop_tint())
}

/// `.empty`, for a project with no tracks: it fills the panel below any
/// alert. The panel itself is then the dropzone.
fn empty_state(cx: &mut Context<MainWindow>) -> impl IntoElement {
    div().flex().flex_1().items_center().justify_center().child(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::S3)
            .px(space::S6)
            .py(space::S12)
            .child(
                svg()
                    .path(Icon::Disc.path())
                    .size(px(56.))
                    .text_color(color::NEON_CYAN),
            )
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .text_size(px(26.))
                    .line_height(relative(1.1))
                    .child("No tracks yet"),
            )
            .child(
                typography::BODY
                    .apply(div())
                    .text_color(color::TEXT_BODY)
                    .child("Drop audio files here, or add them from your computer."),
            )
            .child(add_tracks_button("add-tracks-empty", cx)),
    )
}

/// `.track-row`'s corners.
const ROW_RADIUS: Pixels = px(3.);

/// Widths of the `.track-row` columns that don't stretch.
const PREVIEW_WIDTH: f32 = 44.;
const NUM_WIDTH: f32 = 48.;
const GRIP_WIDTH: f32 = 28.;
const FILE_WIDTH: f32 = 220.;
const LENGTH_WIDTH: f32 = 80.;

/// One `.track-row` or `.track-list__head` line: preview button, number,
/// grip, title, file, length. The head has no grip and no button.
fn columns(
    preview: Option<impl IntoElement>,
    num: impl IntoElement,
    grip: bool,
    title: impl IntoElement,
    file: impl IntoElement,
    length: impl IntoElement,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(space::S3)
        .px(space::S3)
        .child(
            div()
                .w(px(PREVIEW_WIDTH))
                .flex_none()
                .flex()
                .children(preview),
        )
        .child(div().w(px(NUM_WIDTH)).flex_none().child(num))
        .child(
            // `.track-row__grip`: shows the row can be dragged.
            div()
                .w(px(GRIP_WIDTH))
                .flex_none()
                .flex()
                .items_center()
                .when(grip, |el| {
                    el.cursor_grab().child(
                        svg()
                            .path(Icon::Grip.path())
                            .size(px(18.))
                            .text_color(color::TEXT_DIM),
                    )
                }),
        )
        .child(div().flex_1().min_w_0().overflow_hidden().child(title))
        .child(
            div()
                .min_w_0()
                .w(px(FILE_WIDTH))
                .overflow_hidden()
                .child(file),
        )
        .child(div().w(px(LENGTH_WIDTH)).flex_none().child(length))
}

/// `.track-row__artist`: the Track artist, under the title.
fn artist_line(artist: impl Into<SharedString>) -> gpui::Div {
    typography::SMALL
        .apply(div())
        .text_color(color::TEXT_MUTED)
        .whitespace_nowrap()
        .text_ellipsis()
        .child(artist.into())
}

impl MainWindow {
    /// The track list: column headers, rows, then the dropzone.
    fn track_list(&self, lit: bool, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head_label =
            |text: &'static str| TrackedText::new(text, typography::LABEL).color(color::TEXT_DIM);
        // The focused row shows the ring by the same rule as every control.
        let ring_on = burnarr_ui::shows_focus_ring(&self.focus, window, cx)
            .then(|| self.selection.focus())
            .flatten();
        let count = self.project.tracks().len();
        let rows = self
            .project
            .tracks()
            .iter()
            .enumerate()
            .map(|(ix, track)| self.row(ix, track, ring_on == Some(track.id()), cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                columns(
                    None::<gpui::Div>,
                    head_label("#"),
                    false,
                    head_label("Title"),
                    head_label("File"),
                    head_label("Length"),
                )
                .flex_none()
                // Over the rows, not the scrollbar beside them.
                .pr(space::S3 + Scrollbar::WIDTH)
                .pt(px(6.))
                .pb(px(10.))
                .border_b_1()
                .border_color(color::DENIM_500),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("tracks")
                            .role(Role::ListBox)
                            .aria_label("Tracks")
                            .aria_row_count(count)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows),
                    )
                    .child(Scrollbar::for_scroll("tracks-scrollbar", &self.scroll)),
            )
            .child(dropzone(lit))
    }

    fn row(
        &self,
        ix: usize,
        track: &Track,
        focus_ring: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = track.id();
        let view = cx.weak_entity();
        let last = self.project.tracks().len() - 1;
        // The drop line sits on top of the row it goes before, or under the
        // last row when it goes at the end.
        let drop_line = match self.drop_gap {
            Some(gap) if gap == ix => Some((gap, Edge::Top)),
            Some(gap) if gap == ix + 1 && ix == last => Some((gap, Edge::Bottom)),
            _ => None,
        };
        let selected = self.selection.is_selected(id);
        let reading = matches!(track.read_state(), ReadState::Reading);
        let problem = track.problem_text();
        let description = problem.clone();
        let look = self.preview_look(id);
        // Only sound coming out gives the row its magenta look, over
        // selected and error alike; paused rows look as they would.
        let playing = look == PreviewLook::Playing;
        let accent = match (problem.is_some(), selected) {
            _ if playing => color::NEON_PLAY,
            // An error row's number stays red, selected or not.
            (true, _) => color::NEON_ERROR,
            (false, true) => color::NEON_CYAN,
            (false, false) => color::TEXT_DIM,
        };
        let title_color = match (selected, reading) {
            _ if playing => color::NEON_PLAY,
            (true, _) => color::NEON_CYAN,
            (false, true) => color::TEXT_DIM,
            (false, false) => color::TEXT_PRIMARY,
        };
        let group = SharedString::from(format!("track-row-{}", id_number(id)));
        let preview_button = preview::previewable(track).then(|| {
            PreviewButton::new(
                SharedString::from(format!("preview-{ix}")),
                preview::preview_label(track.title(), look),
            )
            .look(look)
            .lit(selected)
            .lit_with(group.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // The list keeps the keyboard, for Space.
                window.focus(&this.focus, cx);
                this.toggle_preview(id, cx)
            }))
        });
        let number = TrackedText::new(format!("{:02}", ix + 1), track_number_style()).color(accent);
        let title = div()
            .debug_selector(move || format!("track-title-{ix}"))
            .flex()
            .items_center()
            .gap(space::S2)
            .when(problem.is_some(), |el| {
                el.child(
                    svg()
                        .path(Icon::Error.path())
                        .flex_none()
                        .size(px(18.))
                        .text_color(color::NEON_ERROR),
                )
            })
            .child(
                typography::ROW_TITLE
                    .apply(div())
                    .min_w_0()
                    .text_color(title_color)
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(SharedString::from(track.title().to_owned())),
            );
        // A row with no artist centres its title; the row's height is fixed
        // either way.
        let artist = self.project.track_artist(track).map(|artist| {
            let name = artist.to_owned();
            artist_line(artist.to_owned())
                .debug_selector(move || format!("track-artist-{ix}: {name}"))
        });
        let title = div().child(title).children(artist);
        // An error row's reason replaces its file name.
        let file = typography::SMALL
            .apply(div())
            .whitespace_nowrap()
            .text_ellipsis()
            .map(|el| match problem {
                Some(reason) => el
                    .debug_selector(move || format!("track-problem-{ix}"))
                    .text_color(color::NEON_ERROR)
                    .child(reason),
                None => el
                    .text_color(color::TEXT_MUTED)
                    .child(SharedString::from(track.file_name().to_owned())),
            });
        let length = div()
            .font_family(font::UI)
            .text_size(px(15.))
            .font_weight(FontWeight(500.))
            .text_color(if track.length().is_none() {
                color::TEXT_DIM
            } else {
                color::TEXT_PRIMARY
            })
            .child(track.length_text());

        div()
            .id(("track", id_number(id)))
            .debug_selector(move || format!("track-row-{ix}"))
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .aria_position_in_set(ix + 1)
            // The reason describes the row (`aria-describedby` in the design).
            .when_some(description, |el, reason| el.aria_description(reason))
            .group(group)
            .relative()
            .flex_none()
            .min_h(size::ROW_HEIGHT)
            .flex()
            .flex_col()
            .justify_center()
            .rounded(ROW_RADIUS)
            .when(!playing, |el| el.hover(|style| style.bg(color::DENIM_600)))
            .when(playing, |el| {
                // `.is-playing`: a magenta fill, inner ring and soft glow;
                // the hot glow is its button's.
                el.bg(play_tint())
                    .shadow(vec![gpui::BoxShadow {
                        color: color::NEON_PLAY_GLOW.into(),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: glow::SOFT_BLUR,
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(
                        div()
                            .debug_selector(move || format!("track-row-{ix}-playing"))
                            .absolute()
                            .inset_0()
                            .rounded(ROW_RADIUS)
                            .border_1()
                            .border_color(color::NEON_PLAY),
                    )
            })
            .when(selected && !playing, |el| {
                el.bg(color::DENIM_600).child(
                    // The 3px cyan inner left edge of a selected row.
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(color::NEON_CYAN),
                )
            })
            .child(columns(preview_button, number, true, title, file, length))
            .when_some(drop_line, |el, (gap, edge)| {
                el.child(drop_line_at(gap, edge))
            })
            .when(focus_ring, |el| {
                // The keyboard's focused row: the yellow focus ring, inside
                // the row so the scroll container doesn't clip it.
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(ROW_RADIUS)
                        .border(focus::WIDTH)
                        .border_color(focus::COLOR),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click_row(id, event, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_track_menu(id, event.position, window, cx)
                }),
            )
            .on_drag(DraggedTracks, move |_, _offset, _window, cx| {
                let lifted = view
                    .update(cx, |this, cx| this.start_drag(id, cx))
                    .unwrap_or_default();
                cx.new(|_| lifted)
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTracks>, _, cx| {
                    this.drag_passed_row(event.event.position, event.bounds, cx)
                }),
            )
    }
}

/// What a row drag carries. The dragged tracks are the selection when it
/// drops, so the payload needs nothing.
struct DraggedTracks;

/// Which edge of a row the drop line sits on.
#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
}

/// `.track-list__drop-line`: a dashed cyan line where dragged rows will
/// land, drawn on the edge of the row beside it.
fn drop_line_at(gap: usize, edge: Edge) -> impl IntoElement {
    div()
        .debug_selector(move || format!("drop-line-{gap}"))
        .absolute()
        .left(space::S3)
        .right(space::S3)
        .map(|el| match edge {
            Edge::Top => el.top_0(),
            Edge::Bottom => el.bottom_0(),
        })
        .h_0()
        .border_b_2()
        .border_dashed()
        .border_color(color::NEON_CYAN)
}

/// The row lifted under the cursor while dragging (`.track-row.is-dragging`):
/// the grabbed row, and how many tracks it carries when it's more than one.
#[derive(Default)]
struct LiftedRow {
    number: String,
    title: String,
    artist: Option<String>,
    length: String,
    count: usize,
    width: Pixels,
}

impl Render for LiftedRow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let carried = (self.count > 1).then(|| {
            TrackedText::new(format!("{} tracks", self.count), typography::LABEL)
                .color(color::NEON_CYAN)
        });
        div()
            .w(self.width)
            // The 12px nudge off the list.
            .ml(space::S3)
            .min_h(size::ROW_HEIGHT)
            .flex()
            .flex_col()
            .justify_center()
            .rounded(ROW_RADIUS)
            .bg(color::DENIM_500)
            // Translucent, so the drop line shows through.
            .opacity(opacity::LIFT)
            .child(columns(
                None::<gpui::Div>,
                TrackedText::new(self.number.clone(), track_number_style()).color(color::NEON_CYAN),
                true,
                div()
                    .child(
                        typography::ROW_TITLE
                            .apply(div())
                            .text_color(color::NEON_CYAN)
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(SharedString::from(self.title.clone())),
                    )
                    .children(self.artist.clone().map(artist_line)),
                div().children(carried),
                div()
                    .font_family(font::UI)
                    .text_size(px(15.))
                    .font_weight(FontWeight(500.))
                    .text_color(color::TEXT_PRIMARY)
                    .child(SharedString::from(self.length.clone())),
            ))
    }
}

/// `.track-row__num`: VT323 at 24px.
fn track_number_style() -> burnarr_ui::TypeStyle {
    burnarr_ui::TypeStyle {
        size: px(24.),
        line_height: 1.,
        ..typography::READOUT
    }
}

fn id_number(id: TrackId) -> u64 {
    id.get()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::path::Path;

    use burnarr_project::{Length, Problem, ReadError, TrackInfo};
    use gpui::{
        ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, TestAppContext,
        VisualTestContext,
    };

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../burnarr-audio/tests/fixtures")
            .join(name)
    }

    /// A file dialog that answers with `answer` and counts how often it opened.
    fn picker(answer: Option<Vec<PathBuf>>) -> (PickTracks, Rc<Cell<usize>>) {
        let opened = Rc::new(Cell::new(0));
        let count = opened.clone();
        let pick: PickTracks = Rc::new(move |_, _| {
            count.set(count.get() + 1);
            Task::ready(answer.clone())
        });
        (pick, opened)
    }

    /// A folder dialog the user cancels.
    fn no_folder() -> PickFolder {
        Rc::new(|_, _| Task::ready(None))
    }

    /// Reads that answer from `answers` by file name (as the real probe
    /// would for those files) and count how often each file was read.
    type Answers = Rc<RefCell<Vec<(&'static str, ReadState)>>>;
    type Reads = Rc<RefCell<Vec<String>>>;

    fn scripted_reads(answers: &[(&'static str, ReadState)]) -> (ReadTrack, Answers, Reads) {
        let answers: Answers = Rc::new(RefCell::new(answers.to_vec()));
        let reads: Reads = Rc::default();
        let (lookup, log) = (answers.clone(), reads.clone());
        let read: ReadTrack = Rc::new(move |path: PathBuf, _| {
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let state = lookup
                .borrow()
                .iter()
                .find(|(file, _)| *file == name)
                .map(|(_, state)| state.clone())
                .expect("an answer for every file");
            log.borrow_mut().push(name);
            Task::ready(state)
        });
        (read, answers, reads)
    }

    fn ready(seconds: u64, channels: u16) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: None,
            artist: None,
            length: Length::new(seconds * 44_100, 44_100),
            channels,
        })
    }

    /// Reads that never finish, so tracks stay Reading.
    fn never_read() -> ReadTrack {
        Rc::new(|_, cx| cx.background_executor().spawn(futures_pending()))
    }

    async fn futures_pending() -> ReadState {
        std::future::pending().await
    }

    fn open(
        cx: &mut TestAppContext,
        io: TrackIo,
    ) -> (gpui::Entity<MainWindow>, &mut VisualTestContext) {
        cx.update(bind_keys);
        let (view, cx) = cx.add_window_view(|window, cx| MainWindow::new(io, window, cx));
        cx.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (view, cx)
    }

    fn files(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, _| {
            this.project()
                .tracks()
                .iter()
                .map(|t| t.file_name().to_owned())
                .collect()
        })
    }

    #[gpui::test]
    fn ctrl_o_adds_the_chosen_files_sorted_naturally_as_reading_rows_and_selects_them(
        cx: &mut TestAppContext,
    ) {
        let (pick_tracks, opened) = picker(Some(
            ["D:/Mix/10 - y.flac", "D:/Mix/2 - x.mp3"]
                .map(PathBuf::from)
                .to_vec(),
        ));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_keystrokes("ctrl-o");

        assert_eq!(opened.get(), 1);
        assert_eq!(files(&view, cx), ["2 - x.mp3", "10 - y.flac"]);
        view.read_with(cx, |this, _| {
            let tracks = this.project().tracks();
            assert!(tracks.iter().all(|t| t.read_state() == &ReadState::Reading));
            assert_eq!(tracks[0].length_text(), "--:--");
            let ids: Vec<TrackId> = tracks.iter().map(Track::id).collect();
            assert_eq!(this.selection(), ids);
        });
    }

    #[gpui::test]
    fn the_add_tracks_button_opens_the_file_dialog(cx: &mut TestAppContext) {
        let (pick_tracks, opened) = picker(None);
        let (_view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        let button = cx.debug_bounds("add-tracks").expect("Add tracks button");

        cx.simulate_click(button.center(), Modifiers::none());

        assert_eq!(opened.get(), 1);
    }

    #[gpui::test]
    fn a_later_add_appends_and_replaces_the_selection(cx: &mut TestAppContext) {
        let answers = Rc::new(RefCell::new(vec![
            vec![PathBuf::from("D:/b.wav")],
            vec![PathBuf::from("D:/a.wav"), PathBuf::from("D:/b.wav")],
        ]));
        let pick_tracks: PickTracks =
            Rc::new(move |_, _| Task::ready(Some(answers.borrow_mut().remove(0))));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_keystrokes("ctrl-o ctrl-o");

        assert_eq!(files(&view, cx), ["b.wav", "a.wav", "b.wav"]);
        view.read_with(cx, |this, _| {
            let ids: Vec<TrackId> = this.project().tracks().iter().map(Track::id).collect();
            assert_eq!(this.selection(), &ids[1..]);
        });
    }

    #[gpui::test]
    fn cancelling_the_file_dialog_changes_nothing(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(None);
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_keystrokes("ctrl-o");

        assert!(files(&view, cx).is_empty());
    }

    #[gpui::test]
    fn finished_reads_show_each_tracks_title_and_length(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![
            fixture("wav-info-title.wav"),
            fixture("mp3-no-xing-header-vbr.mp3"),
            fixture("missing.flac"),
        ]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: crate::track_io::read_track(),
            },
        );

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            let tracks = this.project().tracks();
            let shown: Vec<(&str, String)> = tracks
                .iter()
                .map(|t| (t.title(), t.length_text()))
                .collect();
            assert_eq!(
                shown,
                [
                    ("missing.flac", "--:--".to_owned()),
                    ("mp3-no-xing-header-vbr.mp3", "00:03".to_owned()),
                    ("Wav Info Title", "00:00".to_owned()),
                ]
            );
            assert_eq!(
                tracks[0].read_state(),
                &ReadState::Error(ReadError::Missing)
            );
        });
    }

    /// Opens the window with tracks "1.wav".."n.wav" added, all still reading.
    fn with_tracks(
        cx: &mut TestAppContext,
        n: usize,
    ) -> (gpui::Entity<MainWindow>, &mut VisualTestContext) {
        let (pick_tracks, _) = picker(Some(
            (1..=n)
                .map(|i| PathBuf::from(format!("D:/{i}.wav")))
                .collect(),
        ));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        (view, cx)
    }

    /// Track numbers (from their file names) in list order.
    fn order(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<usize> {
        files(view, cx)
            .iter()
            .map(|f| f.trim_end_matches(".wav").parse().unwrap())
            .collect()
    }

    /// The selected tracks' numbers, in list order.
    fn selected(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<usize> {
        view.read_with(cx, |this, _| {
            this.selection()
                .iter()
                .map(|id| {
                    let track = this.project().tracks().iter().find(|t| t.id() == *id);
                    track
                        .unwrap()
                        .file_name()
                        .trim_end_matches(".wav")
                        .parse()
                        .unwrap()
                })
                .collect()
        })
    }

    fn click_row(cx: &mut VisualTestContext, ix: usize, modifiers: Modifiers) {
        let row = cx
            .debug_bounds(Box::leak(format!("track-row-{ix}").into_boxed_str()))
            .expect("row");
        cx.simulate_click(row.center(), modifiers);
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn reason(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
        view.read_with(cx, |this, _| this.move_reason().map(str::to_owned))
    }

    #[gpui::test]
    fn rows_select_like_a_windows_listbox(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 6);

        click_row(cx, 1, Modifiers::none());
        assert_eq!(selected(&view, cx), [2]);
        click_row(cx, 4, Modifiers::control());
        assert_eq!(selected(&view, cx), [2, 5]);
        click_row(cx, 1, Modifiers::control());
        assert_eq!(selected(&view, cx), [5]);
        // Shift ranges from the last click, even a Ctrl+click that deselected.
        click_row(cx, 4, Modifiers::shift());
        assert_eq!(selected(&view, cx), [2, 3, 4, 5]);
        click_row(cx, 0, Modifiers::none());
        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(selected(&view, cx), [1, 2, 3, 4, 5, 6]);
    }

    #[gpui::test]
    fn alt_arrows_move_the_selection_and_it_follows(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 7);
        click_row(cx, 1, Modifiers::none());
        click_row(cx, 2, Modifiers::control());
        click_row(cx, 5, Modifiers::control());

        cx.simulate_keystrokes("alt-up");
        assert_eq!(order(&view, cx), [2, 3, 1, 4, 6, 5, 7]);
        assert_eq!(selected(&view, cx), [2, 3, 6]);
        cx.simulate_keystrokes("alt-up");
        assert_eq!(order(&view, cx), [2, 3, 1, 6, 4, 5, 7]);

        cx.simulate_keystrokes("alt-down");
        assert_eq!(order(&view, cx), [1, 2, 3, 4, 6, 5, 7]);
        assert_eq!(selected(&view, cx), [2, 3, 6]);
    }

    #[gpui::test]
    fn the_toolbar_moves_and_asks_for_a_selection(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        click_row(cx, 0, Modifiers::none());
        assert_eq!(reason(&view, cx), None, "the edge needs no words");

        click(cx, "move-up");
        assert_eq!(
            order(&view, cx),
            [1, 2, 3],
            "a disabled button does nothing"
        );
        click(cx, "move-down");
        assert_eq!(order(&view, cx), [2, 1, 3]);
        assert_eq!(reason(&view, cx), None);

        cx.simulate_keystrokes("ctrl-a");
        assert_eq!(reason(&view, cx), None);
        click_row(cx, 2, Modifiers::none());
        assert_eq!(reason(&view, cx), None);
        click(cx, "move-down");
        assert_eq!(order(&view, cx), [2, 1, 3]);
        click_row(cx, 2, Modifiers::control());
        assert_eq!(reason(&view, cx).as_deref(), Some("Select tracks to move"));
    }

    #[gpui::test]
    fn remove_takes_the_selection_out_and_selects_the_next_row(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 6);
        click_row(cx, 1, Modifiers::none());
        click_row(cx, 3, Modifiers::control());

        cx.simulate_keystrokes("delete");
        assert_eq!(order(&view, cx), [1, 3, 5, 6]);
        assert_eq!(selected(&view, cx), [3]);
        assert!(!cx.has_pending_prompt(), "removing never confirms");

        click_row(cx, 2, Modifiers::none());
        click_row(cx, 3, Modifiers::shift());
        click(cx, "remove");
        assert_eq!(order(&view, cx), [1, 3]);
        assert_eq!(selected(&view, cx), [3], "the new last row");

        cx.simulate_keystrokes("ctrl-a backspace");
        assert!(order(&view, cx).is_empty());
        assert!(selected(&view, cx).is_empty());
    }

    #[gpui::test]
    fn removing_never_touches_the_files(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("burnarr-remove-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("keep.wav");
        std::fs::write(&file, b"not really audio").unwrap();
        let (pick_tracks, _) = picker(Some(vec![file.clone()]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        assert_eq!(files(&view, cx), ["keep.wav"]);
        cx.simulate_keystrokes("delete");
        assert!(files(&view, cx).is_empty());
        assert!(file.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[gpui::test]
    fn the_keyboard_moves_extends_and_toggles_the_selection(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 5);
        click_row(cx, 1, Modifiers::none());

        cx.simulate_keystrokes("down");
        assert_eq!(selected(&view, cx), [3]);
        cx.simulate_keystrokes("shift-down shift-down");
        assert_eq!(selected(&view, cx), [3, 4, 5]);
        cx.simulate_keystrokes("up");
        assert_eq!(selected(&view, cx), [4]);
        cx.simulate_keystrokes("ctrl-up ctrl-up ctrl-space");
        assert_eq!(selected(&view, cx), [2, 4]);
        cx.simulate_keystrokes("home");
        assert_eq!(selected(&view, cx), [1]);
        cx.simulate_keystrokes("end");
        assert_eq!(selected(&view, cx), [5]);
        cx.simulate_keystrokes("shift-up");
        assert_eq!(selected(&view, cx), [4, 5]);
    }

    fn row_bounds(cx: &mut VisualTestContext, ix: usize) -> gpui::Bounds<gpui::Pixels> {
        cx.debug_bounds(Box::leak(format!("track-row-{ix}").into_boxed_str()))
            .expect("row")
    }

    /// A point in the top quarter of row `ix`: the drop line goes above it.
    fn above_row(cx: &mut VisualTestContext, ix: usize) -> gpui::Point<gpui::Pixels> {
        let row = row_bounds(cx, ix);
        row.origin + gpui::point(px(40.), row.size.height / 4.)
    }

    /// Presses on row `from` and drags to `to`, without letting go.
    fn drag_row(cx: &mut VisualTestContext, from: usize, to: gpui::Point<gpui::Pixels>) {
        let start = row_bounds(cx, from).center();
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + gpui::point(px(0.), px(8.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    }

    fn drop_line(cx: &mut VisualTestContext, gap: usize) -> bool {
        cx.debug_bounds(Box::leak(format!("drop-line-{gap}").into_boxed_str()))
            .is_some()
    }

    #[gpui::test]
    fn dragging_a_selected_row_moves_the_whole_selection_as_one_block(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 7);
        click_row(cx, 1, Modifiers::none());
        click_row(cx, 5, Modifiers::control());

        let to = above_row(cx, 4);
        drag_row(cx, 5, to);
        assert!(drop_line(cx, 4), "a drop line above row 5");
        assert_eq!(order(&view, cx), [1, 2, 3, 4, 5, 6, 7], "nothing moves yet");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());

        assert_eq!(order(&view, cx), [1, 3, 4, 2, 6, 5, 7]);
        assert_eq!(selected(&view, cx), [2, 6]);
        assert!(!drop_line(cx, 4), "the line goes with the drag");
        assert!(view.read_with(cx, |this, _| this.project().is_changed()));
    }

    #[gpui::test]
    fn dragging_an_unselected_row_selects_it_and_moves_only_it(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 5);
        click_row(cx, 0, Modifiers::none());
        click_row(cx, 1, Modifiers::control());

        let to = above_row(cx, 0);
        drag_row(cx, 3, to);
        assert_eq!(selected(&view, cx), [4]);
        assert!(drop_line(cx, 0));
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());

        assert_eq!(order(&view, cx), [4, 1, 2, 3, 5]);
        assert_eq!(selected(&view, cx), [4]);
    }

    #[gpui::test]
    fn dragging_a_row_with_every_track_selected_moves_only_it(cx: &mut TestAppContext) {
        // Adding to a new project selects every track, as Ctrl+A does.
        let (view, cx) = with_tracks(cx, 3);
        assert_eq!(selected(&view, cx), [1, 2, 3]);

        let to = above_row(cx, 0);
        drag_row(cx, 2, to);
        assert_eq!(selected(&view, cx), [3], "the grabbed row alone");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());

        assert_eq!(order(&view, cx), [3, 1, 2]);
    }

    #[gpui::test]
    fn dragging_below_the_last_row_moves_to_the_end(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        click_row(cx, 0, Modifiers::none());
        let last = row_bounds(cx, 2);
        let to = last.bottom_left() - gpui::point(px(-40.), last.size.height / 4.);

        drag_row(cx, 0, to);
        assert!(drop_line(cx, 3));
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());

        assert_eq!(order(&view, cx), [2, 3, 1]);
    }

    #[gpui::test]
    fn an_external_file_drag_over_the_rows_never_reorders(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        let over = above_row(cx, 1);
        cx.simulate_event(FileDropEvent::Entered {
            position: over,
            paths: ExternalPaths(vec![PathBuf::from("D:/4.wav")].into()),
        });
        cx.simulate_event(FileDropEvent::Pending { position: over });
        assert!(
            (0..=3).all(|gap| !drop_line(cx, gap)),
            "files show no drop line"
        );
        cx.simulate_event(FileDropEvent::Submit { position: over });

        assert_eq!(
            order(&view, cx)[..3],
            [1, 2, 3],
            "dropped files are added at the end, never placed among the rows"
        );
    }

    #[gpui::test]
    fn space_does_nothing(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 3);
        click_row(cx, 1, Modifiers::none());
        cx.simulate_keystrokes("space");
        assert_eq!(order(&view, cx), [1, 2, 3]);
        assert_eq!(selected(&view, cx), [2]);
    }

    /// Drags `paths` in from Explorer and drops them at `position`.
    fn drop_files(cx: &mut VisualTestContext, paths: &[PathBuf], position: Point<Pixels>) {
        cx.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths(paths.iter().cloned().collect()),
        });
        cx.simulate_event(FileDropEvent::Submit { position });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn files_dropped_onto_a_row_are_appended_to_the_end(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![PathBuf::from("D:/1.wav")]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        let row = cx.debug_bounds("track-row-0").expect("first row");

        drop_files(
            cx,
            &[
                PathBuf::from("D:/b/10 b.flac"),
                PathBuf::from("D:/b/2 a.mp3"),
            ],
            row.center(),
        );

        assert_eq!(files(&view, cx), ["1.wav", "2 a.mp3", "10 b.flac"]);
    }

    /// A fresh folder of empty files under the system temp folder.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, files: &[&str]) -> Self {
            let root =
                std::env::temp_dir().join(format!("burnarr-main-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for file in files {
                let path = root.join(file);
                std::fs::create_dir_all(path.parent().expect("parent")).expect("create folder");
                std::fs::write(&path, b"").expect("write file");
            }
            Self(root)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn warning(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
        let shown = cx.debug_bounds("skipped-alert").is_some();
        let text = view.read_with(cx, |this, _| this.skipped_warning().map(str::to_owned));
        assert_eq!(shown, text.is_some(), "the warning is drawn when it is set");
        text
    }

    #[gpui::test]
    fn a_dropped_folder_is_searched_recursively_and_skipped_files_are_reported(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new(
            "drop",
            &[
                "Summer/01 a.flac",
                "Summer/cover.jpg",
                "Summer/Disc 2/02 b.mp3",
                "Summer/Disc 2/notes.txt",
                "Summer/Disc 2/scan.pdf",
                "Summer/Disc 2/x.cue",
                "Summer/Disc 2/y.log",
            ],
        );
        let (pick_tracks, _) = picker(None);
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        drop_files(
            cx,
            &[folder.0.join("Summer")],
            gpui::point(px(400.), px(400.)),
        );

        assert_eq!(files(&view, cx), ["01 a.flac", "02 b.mp3"]);
        assert_eq!(
            warning(&view, cx).as_deref(),
            Some("5 files skipped: not audio (cover.jpg, notes.txt, scan.pdf and 2 more).")
        );
    }

    #[gpui::test]
    fn the_next_add_replaces_the_warning(cx: &mut TestAppContext) {
        let answers = Rc::new(RefCell::new(vec![
            vec![PathBuf::from("D:/a.wav"), PathBuf::from("D:/cover.jpg")],
            vec![PathBuf::from("D:/b.wav"), PathBuf::from("D:/notes.txt")],
            vec![PathBuf::from("D:/c.wav")],
        ]));
        let pick_tracks: PickTracks =
            Rc::new(move |_, _| Task::ready(Some(answers.borrow_mut().remove(0))));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_keystrokes("ctrl-o ctrl-o");
        assert_eq!(
            warning(&view, cx).as_deref(),
            Some("1 file skipped: not audio (notes.txt).")
        );

        cx.simulate_keystrokes("ctrl-o");
        assert_eq!(warning(&view, cx), None);
    }

    #[gpui::test]
    fn the_warning_can_be_dismissed(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![
            PathBuf::from("D:/a.wav"),
            PathBuf::from("D:/cover.jpg"),
        ]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        let dismiss = cx.debug_bounds("dismiss-skipped").expect("dismiss button");

        cx.simulate_click(dismiss.center(), Modifiers::none());

        assert_eq!(warning(&view, cx), None);
        assert_eq!(files(&view, cx), ["a.wav"]);
    }

    #[gpui::test]
    fn when_everything_is_skipped_the_warning_sits_above_the_empty_state(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![PathBuf::from("D:/cover.jpg")]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_keystrokes("ctrl-o");

        assert!(files(&view, cx).is_empty());
        assert_eq!(
            warning(&view, cx).as_deref(),
            Some("1 file skipped: not audio (cover.jpg).")
        );
        let alert = cx.debug_bounds("skipped-alert").expect("warning");
        let empty = cx.debug_bounds("add-tracks-empty").expect("empty state");
        assert!(alert.bottom() <= empty.top());
    }

    #[gpui::test]
    fn add_folder_adds_the_audio_found_in_the_chosen_folder(cx: &mut TestAppContext) {
        let folder = Folder::new("pick", &["Mix/b/2.wav", "Mix/1.wav", "Mix/a.txt"]);
        let chosen = folder.0.join("Mix");
        let opened = Rc::new(Cell::new(0));
        let count = opened.clone();
        let pick_folder: PickFolder = Rc::new(move |_, _| {
            count.set(count.get() + 1);
            Task::ready(Some(chosen.clone()))
        });
        let (pick_tracks, _) = picker(None);
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder,
                read_track: never_read(),
            },
        );
        let button = cx.debug_bounds("add-folder").expect("Add folder button");

        cx.simulate_click(button.center(), Modifiers::none());

        assert_eq!(opened.get(), 1);
        assert_eq!(files(&view, cx), ["1.wav", "2.wav"]);
        assert_eq!(
            warning(&view, cx).as_deref(),
            Some("1 file skipped: not audio (a.txt).")
        );
    }

    fn lit(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("dropzone-lit").is_some()
    }

    #[gpui::test]
    fn dragging_files_anywhere_over_the_window_lights_the_dropzone(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![PathBuf::from("D:/1.wav")]));
        let (_view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        assert!(cx.debug_bounds("dropzone").is_some());
        assert!(!lit(cx));

        // Over the header, nowhere near the dropzone.
        let header = cx.debug_bounds("add-tracks").expect("Add tracks button");
        cx.simulate_event(FileDropEvent::Entered {
            position: header.center(),
            paths: ExternalPaths([PathBuf::from("D:/2.wav")].into_iter().collect()),
        });
        assert!(lit(cx));

        cx.simulate_event(FileDropEvent::Exited);
        assert!(!lit(cx));
    }

    #[gpui::test]
    fn an_empty_project_lights_its_empty_state(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(None);
        let (_view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );

        cx.simulate_event(FileDropEvent::Entered {
            position: gpui::point(px(400.), px(400.)),
            paths: ExternalPaths([PathBuf::from("D:/2.wav")].into_iter().collect()),
        });

        assert!(lit(cx));
    }

    /// Reads that finish at once with `seconds` of 44.1 kHz audio.
    fn read_as(seconds: u64) -> ReadTrack {
        Rc::new(move |_, _| {
            Task::ready(ReadState::Ready(TrackInfo {
                title: None,
                artist: None,
                length: Length::new(seconds * 44_100, 44_100),
                channels: 2,
            }))
        })
    }

    #[gpui::test]
    fn capacity_rises_as_track_lengths_are_read_and_counts_gaps_in_2_second_mode(
        cx: &mut TestAppContext,
    ) {
        let (pick_tracks, _) = picker(Some(["D:/1.wav", "D:/2.wav"].map(PathBuf::from).to_vec()));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: read_as(60),
            },
        );
        let used = |view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext| {
            view.read_with(cx, |this, _| this.capacity().used_text())
        };
        assert_eq!(used(&view, cx), "00:00");

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        // Two minutes of audio and the 2-second pregap.
        assert_eq!(used(&view, cx), "02:02");

        super::test_support::choose_two_second_gaps(cx);
        assert_eq!(used(&view, cx), "02:04");
    }

    /// Reads that give "tagged.wav" the tag artist "Polaroid Sun", and can't
    /// find "missing.wav".
    fn read_artists() -> ReadTrack {
        Rc::new(|path: PathBuf, _| {
            Task::ready(if path.ends_with("missing.wav") {
                ReadState::Error(ReadError::Missing)
            } else {
                ReadState::Ready(TrackInfo {
                    title: None,
                    artist: path
                        .ends_with("tagged.wav")
                        .then(|| "Polaroid Sun".to_owned()),
                    length: Length::new(200 * 44_100, 44_100),
                    channels: 2,
                })
            })
        })
    }

    #[gpui::test]
    fn rows_show_the_track_artist_and_are_all_the_same_height(cx: &mut TestAppContext) {
        use super::test_support::shown;

        let (pick_tracks, _) = picker(Some(
            ["D:/missing.wav", "D:/plain.wav", "D:/tagged.wav"]
                .map(PathBuf::from)
                .to_vec(),
        ));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: read_artists(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");

        assert!(shown(cx, "track-artist-2: Polaroid Sun"));
        let heights: Vec<Pixels> = (0..3).map(|ix| row_bounds(cx, ix).size.height).collect();
        assert_eq!(heights, [size::ROW_HEIGHT; 3]);
        let title_offset = |cx: &mut VisualTestContext, ix: usize| {
            let title = cx
                .debug_bounds(Box::leak(format!("track-title-{ix}").into_boxed_str()))
                .expect("title");
            title.center().y - row_bounds(cx, ix).center().y
        };
        assert!(title_offset(cx, 0).abs() < px(1.), "centred on its own");
        assert!(title_offset(cx, 1).abs() < px(1.), "centred on its own");
        assert!(title_offset(cx, 2) < px(-5.), "over its artist");

        view.update(cx, |this, cx| {
            this.project
                .set_album_artist(burnarr_project::Artist::parse("Various").unwrap());
            cx.notify();
        });
        assert!(shown(cx, "track-artist-0: Various"));
        assert!(shown(cx, "track-artist-1: Various"));
        assert!(shown(cx, "track-artist-2: Polaroid Sun"));
        for ix in 0..3 {
            assert_eq!(row_bounds(cx, ix).size.height, size::ROW_HEIGHT);
        }
    }

    /// Why Burn is off, checking the reason is written on screen.
    fn burn_reason(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
        let shown = cx.debug_bounds("burn-reason").is_some();
        let reason = view.read_with(cx, |this, _| this.burn_reason().map(|r| r.to_string()));
        assert_eq!(shown, reason.is_some(), "the reason is visible text");
        reason
    }

    #[gpui::test]
    fn burn_is_off_with_its_reason_written_beside_it(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(vec![PathBuf::from("D:/1.wav")]));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: read_as(42 * 60),
            },
        );
        assert!(cx.debug_bounds("burn").is_some());
        assert_eq!(
            burn_reason(&view, cx).as_deref(),
            Some("Add tracks to burn")
        );

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        assert_eq!(burn_reason(&view, cx), None, "one 42-minute track fits");

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        assert_eq!(
            burn_reason(&view, cx).as_deref(),
            Some("Over by 04:02, remove tracks to fit")
        );
        view.read_with(cx, |this, _| assert_eq!(this.project().tracks().len(), 2));
    }

    #[gpui::test]
    fn burn_waits_for_track_lengths(cx: &mut TestAppContext) {
        let (view, cx) = with_tracks(cx, 2);
        assert_eq!(
            burn_reason(&view, cx).as_deref(),
            Some("Reading track lengths…")
        );
    }

    #[gpui::test]
    fn more_than_99_tracks_can_be_added_and_the_count_turns_red(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(
            (1..=100)
                .map(|i| PathBuf::from(format!("D:/{i}.wav")))
                .collect(),
        ));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: read_as(5),
            },
        );
        assert!(cx.debug_bounds("track-count-over").is_none());

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();

        view.read_with(cx, |this, _| assert_eq!(this.project().tracks().len(), 100));
        assert!(cx.debug_bounds("track-count-over").is_some());
        assert_eq!(
            burn_reason(&view, cx).as_deref(),
            Some("Over the 99-track limit, remove 1 track")
        );
    }
    #[gpui::test]
    fn a_row_can_be_selected_while_it_is_still_being_read(cx: &mut TestAppContext) {
        let (pick_tracks, _) = picker(Some(
            ["D:/1.wav", "D:/2.wav", "D:/3.wav"]
                .map(PathBuf::from)
                .to_vec(),
        ));
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        let row = cx.debug_bounds("track-row-1").expect("second row");

        cx.simulate_click(row.center(), Modifiers::none());

        view.read_with(cx, |this, _| {
            let second = &this.project().tracks()[1];
            assert_eq!(second.read_state(), &ReadState::Reading);
            assert_eq!(this.selection(), [second.id()]);
        });
    }

    fn problems(
        view: &gpui::Entity<MainWindow>,
        cx: &mut VisualTestContext,
    ) -> Vec<Option<Problem>> {
        view.read_with(cx, |this, _| {
            this.project().tracks().iter().map(Track::problem).collect()
        })
    }

    /// Adds one track per answer, in name order, and lets every read finish.
    fn add_and_read<'a>(
        cx: &'a mut TestAppContext,
        answers: &[(&'static str, ReadState)],
    ) -> (
        gpui::Entity<MainWindow>,
        &'a mut VisualTestContext,
        Answers,
        Reads,
    ) {
        let (pick_tracks, _) = picker(Some(
            answers
                .iter()
                .map(|(name, _)| PathBuf::from("D:/Music").join(name))
                .collect(),
        ));
        let (read_track, answers, reads) = scripted_reads(answers);
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track,
            },
        );
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        (view, cx, answers, reads)
    }

    #[gpui::test]
    fn tracks_that_cant_be_burned_show_as_error_rows_under_an_error_alert(cx: &mut TestAppContext) {
        let (view, cx, _, _) = add_and_read(
            cx,
            &[
                ("1.flac", ReadState::Error(ReadError::Missing)),
                ("2.flac", ReadState::Error(ReadError::Unreadable)),
                ("3.flac", ready(3, 2)),
                ("4.flac", ready(200, 6)),
                ("5.flac", ready(200, 2)),
            ],
        );

        assert_eq!(
            problems(&view, cx),
            [
                Some(Problem::Missing),
                Some(Problem::Unreadable),
                Some(Problem::TooShort),
                Some(Problem::TooManyChannels),
                None,
            ]
        );
        assert!(cx.debug_bounds("problem-alert").is_some());
        for reason in [
            "track-problem-0",
            "track-problem-1",
            "track-problem-2",
            "track-problem-3",
        ] {
            assert!(cx.debug_bounds(reason).is_some(), "{reason}");
        }
        assert!(cx.debug_bounds("track-problem-4").is_none());
    }

    #[gpui::test]
    fn there_is_no_error_alert_while_every_track_can_be_burned(cx: &mut TestAppContext) {
        let (_view, cx, _, _) = add_and_read(cx, &[("1.flac", ready(200, 2))]);

        assert!(cx.debug_bounds("problem-alert").is_none());
    }

    #[gpui::test]
    fn an_error_row_selects_like_any_other(cx: &mut TestAppContext) {
        let (view, cx, _, _) = add_and_read(
            cx,
            &[
                ("1.flac", ready(200, 2)),
                ("2.flac", ReadState::Error(ReadError::Missing)),
            ],
        );
        let row = cx.debug_bounds("track-row-1").expect("error row");

        cx.simulate_click(row.center(), Modifiers::none());

        view.read_with(cx, |this, _| {
            assert_eq!(this.selection(), [this.project().tracks()[1].id()]);
        });
    }

    #[gpui::test]
    fn error_rows_multi_select_move_and_remove_like_any_other(cx: &mut TestAppContext) {
        let (view, cx, _, _) = add_and_read(
            cx,
            &[
                ("1.flac", ready(200, 2)),
                ("2.flac", ReadState::Error(ReadError::Missing)),
                ("3.flac", ready(3, 2)),
                ("4.flac", ready(200, 2)),
            ],
        );

        click_row(cx, 1, Modifiers::none());
        click_row(cx, 2, Modifiers::shift());
        cx.simulate_keystrokes("alt-up");
        assert_eq!(files(&view, cx), ["2.flac", "3.flac", "1.flac", "4.flac"]);

        cx.simulate_keystrokes("delete");
        assert_eq!(files(&view, cx), ["1.flac", "4.flac"]);
        assert_eq!(problems(&view, cx), [None, None]);
        assert!(
            cx.debug_bounds("problem-alert").is_none(),
            "the alert goes with the last error row"
        );
        view.read_with(cx, |this, _| {
            assert_eq!(this.selection(), [this.project().tracks()[0].id()]);
        });
    }

    #[gpui::test]
    fn getting_focus_back_reads_missing_and_unreadable_files_again(cx: &mut TestAppContext) {
        let (view, cx, answers, reads) = add_and_read(
            cx,
            &[
                ("1.flac", ReadState::Error(ReadError::Missing)),
                ("2.flac", ReadState::Error(ReadError::Unreadable)),
                ("3.flac", ready(3, 2)),
                ("4.flac", ready(200, 6)),
                ("5.flac", ready(200, 2)),
            ],
        );
        reads.borrow_mut().clear();
        // The user restores 1.flac in Explorer while the window is in the background.
        answers.borrow_mut()[0].1 = ready(200, 2);

        cx.deactivate_window();
        cx.run_until_parked();
        assert!(reads.borrow().is_empty(), "losing focus reads nothing");
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();

        assert_eq!(*reads.borrow(), ["1.flac", "2.flac"]);
        assert_eq!(
            problems(&view, cx),
            [
                None,
                Some(Problem::Unreadable),
                Some(Problem::TooShort),
                Some(Problem::TooManyChannels),
                None,
            ]
        );
    }
}
