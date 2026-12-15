//! The main window: the project's header and its track list.

use std::path::PathBuf;
use std::rc::Rc;

use burnarr_audio::Gathered;
use burnarr_project::{
    Capacity, CapacityLevel, GapMode, Problem, Project, ReadState, Track, TrackId, layout,
};
use burnarr_ui::{
    Alert, Button, Icon, Meter, MeterState, Segmented, TrackedText, WindowFrame,
    tokens::{color, font, radius, size, space, typography},
};
use gpui::{
    App, ClickEvent, Context, DispatchPhase, DragMoveEvent, ExternalPaths, FileDropEvent,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyBinding, MouseUpEvent, Render,
    ScrollHandle, SharedString, Subscription, Task, Window, actions, canvas, div, prelude::*, px,
    relative, svg,
};

use crate::skipped::skipped_message;

actions!(burnarr, [AddTracks, AddFolder]);

/// The main window's keyboard shortcuts.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-o", AddTracks, None)]);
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
    selection: Vec<TrackId>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    io: TrackIo,
    /// The paths of files being dragged in from Explorer, until they're
    /// dropped or leave the window.
    incoming: Option<Vec<PathBuf>>,
    /// The last add's warning about files that weren't audio.
    skipped: Option<SharedString>,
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
        Self {
            project: Project::new(),
            selection: Vec::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            io,
            incoming: None,
            skipped: None,
            _activation: activation,
        }
    }

    #[cfg(test)]
    pub fn project(&self) -> &Project {
        &self.project
    }

    #[cfg(test)]
    pub fn selection(&self) -> &[TrackId] {
        &self.selection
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
    /// dropped, anywhere on the window, and are added like Add tracks.
    fn drop_files(&mut self, cx: &mut Context<Self>) {
        if let Some(paths) = self.incoming.take() {
            self.add_paths(paths, cx);
            cx.notify();
        }
    }

    /// Whether files from Explorer are being dragged over the window.
    fn files_over(&self, cx: &App) -> bool {
        self.incoming.is_some() && cx.has_active_drag()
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
        self.selection = added;
        cx.notify();
    }

    fn dismiss_skipped(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.skipped = None;
        cx.notify();
    }

    /// Reads one track's file in the background and records what it found.
    fn read(&mut self, id: TrackId, path: PathBuf, cx: &mut Context<Self>) {
        let read = (self.io.read_track)(path, cx);
        cx.spawn(async move |this, cx| {
            let state = read.await;
            this.update(cx, |this, cx| {
                if this.project.set_read_state(id, state) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Reads the files of missing and unreadable tracks again. Their rows
    /// keep showing the problem until the new read finishes.
    fn read_problem_files_again(&mut self, cx: &mut Context<Self>) {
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

    fn select(&mut self, id: TrackId, cx: &mut Context<Self>) {
        self.selection = vec![id];
        cx.notify();
    }

    fn set_gap_mode(&mut self, mode: GapMode, cx: &mut Context<Self>) {
        self.project.set_gap_mode(mode);
        cx.notify();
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lit = self.files_over(cx);
        let empty = self.project.tracks().is_empty();
        let body = panel()
            .relative()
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
                    el.child(self.track_list(lit, cx))
                }
            });
        div()
            .id("main-window")
            .key_context("MainWindow")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::add_tracks))
            .on_action(cx.listener(Self::add_folder))
            .on_drag_move(cx.listener(Self::drag_files_over))
            .on_file_drop_exit(cx.listener(Self::drag_files_out))
            .relative()
            .size_full()
            .child(drop_catcher(cx))
            .child(
                WindowFrame::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .child(header(cx))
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
            )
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
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    view.update(cx, |this, cx| this.drop_files(cx)).ok();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

impl MainWindow {
    /// `.footerbar`: the gap mode and the capacity meter. (The Burn button
    /// joins them at the right end.)
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.project.gap_mode();
        let gap_mode = Segmented::new("gap-mode", "Gap mode")
            .segment(
                "gap-gapless",
                "Gapless",
                mode == GapMode::Gapless,
                cx.listener(|this, _: &ClickEvent, _, cx| this.set_gap_mode(GapMode::Gapless, cx)),
            )
            .segment(
                "gap-two-seconds",
                "2-second gaps",
                mode == GapMode::TwoSeconds,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.set_gap_mode(GapMode::TwoSeconds, cx)
                }),
            );
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(space::S6)
            .px(px(28.))
            .py(px(20.))
            .bg(color::DENIM_900)
            .border_t_1()
            .border_color(color::DENIM_500)
            .child(gap_mode)
            .child(capacity_meter(self.project.tracks().len(), self.capacity()))
    }
}

/// The capacity meter with its label and "used / 80:00" readout. Over 80:00
/// the label says by how much.
fn capacity_meter(tracks: usize, capacity: Capacity) -> impl IntoElement {
    let state = match capacity.level() {
        CapacityLevel::Fits => MeterState::Ok,
        CapacityLevel::Tight => MeterState::Warn,
        CapacityLevel::Over => MeterState::Error,
    };
    let count = if tracks == 1 {
        "1 track".to_owned()
    } else {
        format!("{tracks} tracks")
    };
    let disc = match capacity.over_by_text() {
        Some(over) => TrackedText::new(format!(" · Over by {over}"), typography::LABEL)
            .color(color::NEON_ERROR),
        None => TrackedText::new(" · 80 min CD-R", typography::LABEL).color(color::TEXT_MUTED),
    };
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
        .flex_grow(1.)
        .flex_basis(px(280.))
        .min_w_0()
        .child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(space::S3)
                .child(
                    div()
                        .flex()
                        .child(TrackedText::new(count, typography::LABEL).color(color::TEXT_MUTED))
                        .child(disc),
                )
                .child(readout),
        )
        .child(Meter::new(capacity.fill(), state).tick(Capacity::TICK))
}

fn add_tracks_button(id: &'static str, cx: &mut Context<MainWindow>) -> impl IntoElement {
    div().debug_selector(|| id.into()).child(
        Button::primary(id, "Add tracks…").icon(Icon::Add).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.add_tracks(&AddTracks, window, cx)),
        ),
    )
}

/// `.window__header`: what the window holds, and its actions.
fn header(cx: &mut Context<MainWindow>) -> impl IntoElement {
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
                .child(typography::TITLE.apply(div()).child("Untitled")),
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
                ),
        )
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

/// Widths of the `.track-row` columns that don't stretch.
const NUM_WIDTH: f32 = 48.;
const FILE_WIDTH: f32 = 220.;
const LENGTH_WIDTH: f32 = 80.;

/// One `.track-row` or `.track-list__head` line: number, title, file, length.
fn columns(
    num: impl IntoElement,
    title: impl IntoElement,
    file: impl IntoElement,
    length: impl IntoElement,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(space::S3)
        .px(space::S3)
        .child(div().w(px(NUM_WIDTH)).flex_none().child(num))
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

impl MainWindow {
    /// The track list: column headers, rows, then the dropzone.
    fn track_list(&self, lit: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let head_label =
            |text: &'static str| TrackedText::new(text, typography::LABEL).color(color::TEXT_DIM);
        let rows = self
            .project
            .tracks()
            .iter()
            .enumerate()
            .map(|(ix, track)| self.row(ix, track, cx));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                columns(
                    head_label("#"),
                    head_label("Title"),
                    head_label("File"),
                    head_label("Length"),
                )
                .flex_none()
                .pt(px(6.))
                .pb(px(10.))
                .border_b_1()
                .border_color(color::DENIM_500),
            )
            .child(
                div()
                    .id("tracks")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .child(dropzone(lit))
    }

    fn row(&self, ix: usize, track: &Track, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = track.id();
        let selected = self.selection.contains(&id);
        let reading = matches!(track.read_state(), ReadState::Reading);
        let problem = track.problem_text();
        let description = problem.clone();
        let accent = match (problem.is_some(), selected) {
            // An error row's number stays red, selected or not.
            (true, _) => color::NEON_ERROR,
            (false, true) => color::NEON_CYAN,
            (false, false) => color::TEXT_DIM,
        };
        let title_color = match (selected, reading) {
            (true, _) => color::NEON_CYAN,
            (false, true) => color::TEXT_DIM,
            (false, false) => color::TEXT_PRIMARY,
        };
        let number = TrackedText::new(format!("{:02}", ix + 1), track_number_style()).color(accent);
        let title = div()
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
            // The reason describes the row (`aria-describedby` in the design).
            .when_some(description, |el, reason| el.aria_description(reason))
            .relative()
            .flex_none()
            .min_h(size::ROW_HEIGHT)
            .flex()
            .flex_col()
            .justify_center()
            .rounded(px(3.))
            .hover(|style| style.bg(color::DENIM_600))
            .when(selected, |el| {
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
            .child(columns(number, title, file, length))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| this.select(id, cx)))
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

    use burnarr_project::{GapMode, Length, Problem, ReadError, TrackInfo};
    use gpui::{
        ExternalPaths, FileDropEvent, Modifiers, Pixels, Point, TestAppContext, VisualTestContext,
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

    #[gpui::test]
    fn the_gap_mode_control_sets_the_projects_gap_mode_and_marks_it_changed(
        cx: &mut TestAppContext,
    ) {
        let (pick_tracks, _) = picker(None);
        let (view, cx) = open(
            cx,
            TrackIo {
                pick_tracks,
                pick_folder: no_folder(),
                read_track: never_read(),
            },
        );
        view.read_with(cx, |this, _| {
            assert_eq!(this.project().gap_mode(), GapMode::Gapless);
            assert!(!this.project().is_changed());
        });

        let two_seconds = cx.debug_bounds("gap-two-seconds").expect("2-second gaps");
        cx.simulate_click(two_seconds.center(), Modifiers::none());

        view.read_with(cx, |this, _| {
            assert_eq!(this.project().gap_mode(), GapMode::TwoSeconds);
            assert!(this.project().is_changed());
        });

        let gapless = cx.debug_bounds("gap-gapless").expect("Gapless");
        cx.simulate_click(gapless.center(), Modifiers::none());

        view.read_with(cx, |this, _| {
            assert_eq!(this.project().gap_mode(), GapMode::Gapless)
        });
    }

    /// Reads that finish at once with `seconds` of 44.1 kHz audio.
    fn read_as(seconds: u64) -> ReadTrack {
        Rc::new(move |_, _| {
            Task::ready(ReadState::Ready(TrackInfo {
                title: None,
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

        let two_seconds = cx.debug_bounds("gap-two-seconds").expect("2-second gaps");
        cx.simulate_click(two_seconds.center(), Modifiers::none());
        assert_eq!(used(&view, cx), "02:04");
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
