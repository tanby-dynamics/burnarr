//! Previewing a Track from its row (GLOSSARY "Preview"): the round button
//! at the start of each row, Space on the focused row, and the Preview item
//! of the track context menu. One Track previews at a time; its file plays
//! as it is, through `burnarr-preview`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use burnarr_preview::{Preview, PreviewError, PreviewState, Previewer};
use burnarr_project::{ReadState, Track, TrackId};
use burnarr_ui::PreviewLook;
use gpui::{App, Context, KeyBinding, SharedString, actions, prelude::*};

use super::MainWindow;

actions!(
    burnarr,
    [
        /// Space: previews the focused row, or pauses it.
        PreviewFocused,
        /// The track context menu's Preview item: the right-clicked row.
        PreviewMenuTrack,
    ]
);

/// How often a preview is checked for having ended or failed.
const POLL_EVERY: Duration = Duration::from_millis(100);

/// What the row's button, the deck's button and the menu item are called
/// while sound is coming out.
pub(super) const PAUSE_PREVIEW: &str = "Pause preview";

/// Space previews or pauses the focused row.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("space", PreviewFocused, Some("MainWindow"))]);
}

/// The system's previewer, or in tests one that plays nothing, so a test
/// never opens an audio device.
fn previewer() -> Arc<dyn Previewer> {
    #[cfg(not(test))]
    return Arc::new(burnarr_preview::RodioPreviewer::new());
    #[cfg(test)]
    return Arc::new(burnarr_preview::FakePreviewer::new());
}

/// The main window's previewing: what plays previews, the one preview, and
/// why the last one couldn't start or stopped.
pub(super) struct Previews {
    previewer: Arc<dyn Previewer>,
    /// The Track previewing now, playing or paused, or ended or failed
    /// until the next check notices.
    pub(super) now: Option<Previewing>,
    /// Counts the previews started, so a finished one's checks stop.
    serial: u64,
    /// Why the last preview couldn't start or stopped, for the deck, until
    /// the next preview starts.
    pub(super) failure: Option<SharedString>,
}

impl Previews {
    pub(super) fn new() -> Self {
        Self {
            previewer: previewer(),
            now: None,
            serial: 0,
            failure: None,
        }
    }
}

/// The Track previewing now.
pub(super) struct Previewing {
    pub(super) track: TrackId,
    pub(super) preview: Box<dyn Preview>,
    /// Tells this preview's checks from an earlier one's.
    serial: u64,
}

impl Previewing {
    /// How its button looks while it plays or is paused; `None` once it
    /// has ended or failed.
    pub(super) fn look(&self) -> Option<PreviewLook> {
        match self.preview.state() {
            PreviewState::Playing => Some(PreviewLook::Playing),
            PreviewState::Paused => Some(PreviewLook::Paused),
            PreviewState::Ended | PreviewState::Failed(_) => None,
        }
    }
}

/// Whether a Track's row has a preview button: not while it's being read,
/// nor when its file is missing or can't be read. Too short and 5.1 rows
/// keep it.
pub(super) fn previewable(track: &Track) -> bool {
    matches!(track.read_state(), ReadState::Ready(_))
}

/// The preview button's accessible name.
pub(super) fn preview_label(title: &str, look: PreviewLook) -> String {
    match look {
        PreviewLook::Playing => PAUSE_PREVIEW.to_owned(),
        PreviewLook::Rest | PreviewLook::Paused => format!("Preview {title}"),
    }
}

/// What the deck says when a preview couldn't start or stopped: what
/// happened, then what to do.
fn failure_text(error: PreviewError, title: &str) -> String {
    match error {
        PreviewError::NoOutput => {
            "Can't preview · no audio output found. Connect speakers or headphones.".to_owned()
        }
        PreviewError::OutputLost => {
            "Can't preview · the audio output went away. Reconnect it and press ▶.".to_owned()
        }
        PreviewError::StoppedPartway => format!(
            "Can't preview · {title} stopped partway through. Replace its file if it's damaged."
        ),
        PreviewError::Missing | PreviewError::Unreadable => {
            format!("Can't preview · can't read {title}. Its row says what's wrong.")
        }
    }
}

impl MainWindow {
    /// Previews through `previewer` instead of the system's output.
    #[cfg(test)]
    pub fn with_previewer(mut self, previewer: Arc<dyn Previewer>) -> Self {
        self.previews.previewer = previewer;
        self
    }

    /// The preview, while it's playing or paused: one that has ended or
    /// failed but isn't checked yet counts as gone.
    pub(super) fn live_preview(&self) -> Option<&Previewing> {
        self.previews.now.as_ref().filter(|p| p.look().is_some())
    }

    /// How `id`'s preview button looks: playing, paused or at rest.
    pub(super) fn preview_look(&self, id: TrackId) -> PreviewLook {
        self.live_preview()
            .filter(|previewing| previewing.track == id)
            .and_then(Previewing::look)
            .unwrap_or(PreviewLook::Rest)
    }

    /// The row's button, Space and the menu item: ▶ starts `id` from the
    /// beginning, stopping any other preview; ❚❚ pauses; ▶ on a paused
    /// Track resumes it.
    pub(super) fn toggle_preview(&mut self, id: TrackId, cx: &mut Context<Self>) {
        match self.preview_look(id) {
            PreviewLook::Playing => self.with_preview(|preview| preview.pause()),
            PreviewLook::Paused => self.with_preview(|preview| preview.resume()),
            PreviewLook::Rest => self.start_preview(id, cx),
        }
        cx.notify();
    }

    fn with_preview(&self, f: impl FnOnce(&dyn Preview)) {
        if let Some(previewing) = &self.previews.now {
            f(previewing.preview.as_ref());
        }
    }

    fn start_preview(&mut self, id: TrackId, cx: &mut Context<Self>) {
        let Some(track) = self.project.track(id).filter(|t| previewable(t)) else {
            return;
        };
        let (path, title): (PathBuf, String) = (track.path().to_owned(), track.title().to_owned());
        self.stop_preview(cx);
        self.previews.failure = None;
        // Never waits on the audio device: no output shows up at the
        // next check.
        match self.previews.previewer.play(&path) {
            Ok(preview) => {
                self.previews.serial += 1;
                let serial = self.previews.serial;
                self.previews.now = Some(Previewing {
                    track: id,
                    preview,
                    serial,
                });
                self.watch_preview(serial, cx);
            }
            Err(error) => {
                self.previews.failure = Some(failure_text(error, &title).into());
                // The file changed since it was read: read it again, so
                // its row says what's wrong now.
                if matches!(error, PreviewError::Missing | PreviewError::Unreadable) {
                    self.read(id, path, cx);
                }
            }
        }
    }

    /// Checks the preview `serial` until it ends, fails or is replaced.
    fn watch_preview(&self, serial: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_EVERY).await;
                let going = this
                    .update(cx, |this, cx| this.check_preview(serial, cx))
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
    }

    /// At the end of the file the preview stops and its row goes back to
    /// normal; it never moves on. A failure stops it and says why. Returns
    /// whether preview `serial` is still going.
    fn check_preview(&mut self, serial: u64, cx: &mut Context<Self>) -> bool {
        let Some(previewing) = self.previews.now.as_ref().filter(|p| p.serial == serial) else {
            return false;
        };
        match previewing.preview.state() {
            // A playing preview's readouts move: redraw them.
            PreviewState::Playing => {
                cx.notify();
                return true;
            }
            PreviewState::Paused => return true,
            PreviewState::Ended => {}
            PreviewState::Failed(error) => {
                let title = self
                    .project
                    .track(previewing.track)
                    .map(|t| t.title().to_owned())
                    .unwrap_or_default();
                self.previews.failure = Some(failure_text(error, &title).into());
            }
        }
        self.previews.now = None;
        cx.notify();
        false
    }

    /// Stops the preview, playing or paused, without asking.
    pub(super) fn stop_preview(&mut self, cx: &mut Context<Self>) {
        if self.previews.now.take().is_some() {
            cx.notify();
        }
    }

    /// Stops the preview if its Track is gone or no longer has a button:
    /// removed, or its file has gone missing.
    pub(super) fn keep_preview_valid(&mut self, cx: &mut Context<Self>) {
        let Some(previewing) = &self.previews.now else {
            return;
        };
        if !self
            .project
            .track(previewing.track)
            .is_some_and(previewable)
        {
            self.stop_preview(cx);
        }
    }

    /// Registers Space and the menu item on the window's root.
    pub(super) fn preview_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &PreviewFocused, window, cx| {
            // On a focused footer button Space presses it.
            if this.footer_has_focus(window) {
                cx.propagate();
                return;
            }
            if let Some(id) = this.selection.focus() {
                this.toggle_preview(id, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PreviewMenuTrack, _, cx| {
            if let Some(id) = this.menu_track {
                this.toggle_preview(id, cx);
            }
        }))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;

    use burnarr_burn::FakeDrives;
    use burnarr_preview::FakePreviewer;
    use burnarr_project::{Length, ReadError, TrackInfo};
    use gpui::{
        Entity, Modifiers, MouseButton, MouseDownEvent, Task, TestAppContext, VisualTestContext,
    };

    use super::super::test_support::{click, leak, open_window_with, shown};
    use super::super::{BurnSetup, ReadTrack, TrackIo};
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    pub(in crate::main_window) fn ready(seconds: u64, channels: u16) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: None,
            artist: None,
            length: Length::new(seconds * 44_100, 44_100),
            channels,
        })
    }

    /// Opens the window previewing through a fake, with one track per
    /// state, "1.wav", "2.wav" and so on, all selected.
    pub(in crate::main_window) fn with_tracks(
        cx: &mut TestAppContext,
        states: Vec<ReadState>,
    ) -> (Entity<MainWindow>, &mut VisualTestContext, FakePreviewer) {
        let paths: Vec<PathBuf> = (1..=states.len())
            .map(|i| PathBuf::from(format!("D:/{i}.wav")))
            .collect();
        let read: ReadTrack = Rc::new(move |path: PathBuf, cx| {
            let name = path.file_stem().unwrap().to_str().unwrap();
            let state = states[name.parse::<usize>().unwrap() - 1].clone();
            match state {
                ReadState::Reading => cx.background_executor().spawn(std::future::pending()),
                state => Task::ready(state),
            }
        });
        let io = TrackIo {
            pick_tracks: Rc::new(move |_, _| Task::ready(Some(paths.clone()))),
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: read,
        };
        let fake = FakePreviewer::new();
        let previewer = fake.clone();
        let (view, cx) = open_window_with(cx, io, move |window| {
            window
                .with_previewer(Arc::new(previewer))
                .with_burn_setup(BurnSetup {
                    drives: Arc::new(FakeDrives(Vec::new())),
                    cache_root: std::env::temp_dir().join("burnarr-preview-tests"),
                    observer: None,
                })
        });
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        (view, cx, fake)
    }

    pub(in crate::main_window) fn three(
        cx: &mut TestAppContext,
    ) -> (Entity<MainWindow>, &mut VisualTestContext, FakePreviewer) {
        with_tracks(cx, vec![ready(180, 2), ready(180, 2), ready(180, 2)])
    }

    pub(in crate::main_window) fn path(n: usize) -> PathBuf {
        PathBuf::from(format!("D:/{n}.wav"))
    }

    /// Lets the window check on its preview.
    pub(in crate::main_window) fn tick(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(POLL_EVERY * 2);
        cx.run_until_parked();
    }

    pub(in crate::main_window) fn look(
        view: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        ix: usize,
    ) -> PreviewLook {
        view.read_with(cx, |this, _| this.preview_look(this.order()[ix]))
    }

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

    /// Why the last preview couldn't start or stopped, as the deck says.
    fn failure(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
        view.read_with(cx, |this, _| {
            this.previews.failure.as_ref().map(|t| t.to_string())
        })
    }

    #[gpui::test]
    fn the_preview_button_plays_its_rows_file_without_touching_the_selection(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("home");
        assert_eq!(selected(&view, cx), [1]);

        click(cx, "preview-1");

        assert_eq!(fake.sounding(), [path(2)]);
        assert_eq!(look(&view, cx, 1), PreviewLook::Playing);
        assert_eq!(selected(&view, cx), [1], "the selection is left alone");
    }

    #[gpui::test]
    fn pause_keeps_the_position_and_play_resumes_from_it(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.advance(MINUTE / 2);

        click(cx, "preview-0");
        assert_eq!(look(&view, cx, 0), PreviewLook::Paused);
        assert!(fake.sounding().is_empty());
        assert_eq!(fake.paused(), [path(1)]);
        fake.advance(MINUTE);
        tick(cx);
        assert_eq!(
            fake.position(),
            Some(MINUTE / 2),
            "paused time doesn't count"
        );

        click(cx, "preview-0");
        assert_eq!(look(&view, cx, 0), PreviewLook::Playing);
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(fake.position(), Some(MINUTE / 2));
        assert_eq!(fake.asked(), [path(1)], "resumed, not started again");
    }

    #[gpui::test]
    fn only_one_track_previews_at_a_time(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        click(cx, "preview-1");
        assert_eq!(fake.sounding(), [path(2)], "a playing preview stops");
        assert_eq!(look(&view, cx, 0), PreviewLook::Rest);

        click(cx, "preview-1");
        assert_eq!(fake.paused(), [path(2)]);
        click(cx, "preview-2");
        assert_eq!(fake.sounding(), [path(3)]);
        assert!(fake.paused().is_empty(), "so does a paused one");
        assert_eq!(look(&view, cx, 1), PreviewLook::Rest);
    }

    #[gpui::test]
    fn starting_a_track_again_after_it_stopped_starts_from_the_beginning(cx: &mut TestAppContext) {
        let (_view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.advance(MINUTE);
        click(cx, "preview-1");
        click(cx, "preview-0");
        assert_eq!(fake.asked(), [path(1), path(2), path(1)]);
        assert_eq!(fake.position(), Some(Duration::ZERO));
    }

    #[gpui::test]
    fn the_end_of_the_file_stops_the_preview_and_never_moves_on(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.advance(3 * MINUTE);
        tick(cx);

        assert_eq!(look(&view, cx, 0), PreviewLook::Rest);
        assert!(view.read_with(cx, |this, _| this.previews.now.is_none()));
        assert!(fake.sounding().is_empty());
        assert_eq!(fake.asked(), [path(1)], "the next track doesn't start");
        assert_eq!(failure(&view, cx), None);
    }

    #[gpui::test]
    fn rows_being_read_or_whose_files_cant_be_read_have_no_button(cx: &mut TestAppContext) {
        let (_view, cx, _fake) = with_tracks(
            cx,
            vec![
                ReadState::Reading,
                ReadState::Error(ReadError::Missing),
                ReadState::Error(ReadError::Unreadable),
                // Too short to burn, and 5.1: they still preview.
                ready(2, 2),
                ready(180, 6),
                ready(180, 2),
            ],
        );
        let buttons: Vec<bool> = (0..6)
            .map(|ix| shown(cx, format!("preview-{ix}")))
            .collect();
        assert_eq!(buttons, [false, false, false, true, true, true]);
    }

    #[gpui::test]
    fn double_clicking_the_button_never_opens_track_details(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("home");
        let button = cx.debug_bounds("preview-2").unwrap();
        for click_count in [1, 2] {
            cx.simulate_event(MouseDownEvent {
                position: button.center(),
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
                first_mouse: false,
            });
            cx.simulate_mouse_up(button.center(), MouseButton::Left, Modifiers::none());
        }
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(selected(&view, cx), [1]);
        assert_eq!(fake.paused(), [path(3)], "played, then paused");
    }

    #[gpui::test]
    fn pressing_the_button_and_moving_never_drags_the_row(cx: &mut TestAppContext) {
        let (view, cx, _fake) = three(cx);
        cx.simulate_keystrokes("home");
        let start = cx.debug_bounds("preview-0").unwrap().center();
        let end = cx.debug_bounds("track-row-2").unwrap().bottom_left()
            + gpui::point(gpui::px(40.), gpui::px(-4.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + gpui::point(gpui::px(0.), gpui::px(8.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(files(&view, cx), ["1.wav", "2.wav", "3.wav"]);
    }

    #[gpui::test]
    fn removing_the_previewing_track_stops_it_but_removing_another_doesnt(cx: &mut TestAppContext) {
        let (_view, cx, fake) = three(cx);
        click(cx, "preview-1");
        cx.simulate_keystrokes("end delete");
        assert_eq!(fake.sounding(), [path(2)]);
        cx.simulate_keystrokes("end delete");
        assert!(fake.sounding().is_empty());
    }

    #[gpui::test]
    fn removing_a_paused_track_stops_it_too(cx: &mut TestAppContext) {
        let (_view, cx, fake) = three(cx);
        click(cx, "preview-0");
        click(cx, "preview-0");
        cx.simulate_keystrokes("home delete");
        assert!(fake.paused().is_empty());
    }

    #[gpui::test]
    fn a_new_project_stops_the_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        view.update(cx, |this, _| this.project.mark_saved());
        click(cx, "preview-0");
        cx.simulate_keystrokes("ctrl-n");
        cx.run_until_parked();
        assert!(view.read_with(cx, |this, _| this.project().tracks().is_empty()));
        assert!(fake.sounding().is_empty());
    }

    #[gpui::test]
    fn opening_a_project_stops_the_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        let file =
            std::env::temp_dir().join(format!("burnarr-preview-open-{}.burn", std::process::id()));
        std::fs::write(&file, burnarr_project::Project::new().to_burn(&file)).unwrap();
        click(cx, "preview-0");
        cx.update(|window, cx| {
            view.update(cx, |this, cx| this.open_file(file.clone(), window, cx))
        });
        cx.run_until_parked();
        std::fs::remove_file(&file).ok();
        assert!(fake.sounding().is_empty());
    }

    #[gpui::test]
    fn opening_the_burn_dialog_stops_the_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        click(cx, "preview-0");
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert!(view.read_with(cx, |this, _| this.burn_dialog().is_some()));
        assert!(fake.paused().is_empty());
        assert!(fake.sounding().is_empty());
    }

    #[gpui::test]
    fn the_file_going_missing_stops_the_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        view.update(cx, |this, cx| {
            let id = this.order()[0];
            this.set_read_state(id, ReadState::Error(ReadError::Missing), cx);
        });
        assert!(fake.sounding().is_empty());
        assert!(!shown(cx, "preview-0"));
    }

    #[gpui::test]
    fn closing_the_window_stops_the_preview_without_asking(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        view.update(cx, |this, _| this.project.mark_saved());
        click(cx, "preview-0");
        click(cx, "menu-File");
        click(cx, "menu-item-Exit");
        assert!(fake.sounding().is_empty());
    }

    #[gpui::test]
    fn moving_selecting_and_editing_keep_it_playing(cx: &mut TestAppContext) {
        let (_view, cx, fake) = three(cx);
        click(cx, "preview-0");
        // Selection changes and moves, by keyboard and toolbar.
        cx.simulate_keystrokes("home alt-down down shift-up ctrl-a");
        click(cx, "move-down");
        // Track details and Project properties.
        cx.simulate_keystrokes("end f2");
        assert!(shown(cx, "track-details-dialog"));
        cx.simulate_keystrokes("x enter");
        cx.simulate_keystrokes("ctrl-p");
        cx.simulate_keystrokes("y enter");
        cx.run_until_parked();
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(fake.asked(), [path(1)]);
    }

    #[gpui::test]
    fn losing_focus_or_minimising_keeps_it_playing(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.advance(MINUTE);
        cx.deactivate_window();
        tick(cx);
        // Minimised: the platform stops presenting the window.
        let window = cx.window_handle();
        cx.simulate_window_visibility_change(window, gpui::WindowVisibility::Hidden);
        fake.advance(MINUTE);
        tick(cx);
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(fake.position(), Some(2 * MINUTE), "it kept going");
        assert_eq!(look(&view, cx, 0), PreviewLook::Playing);

        cx.simulate_window_visibility_change(window, gpui::WindowVisibility::Visible);
        tick(cx);
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(fake.asked(), [path(1)], "never started again");
    }

    #[gpui::test]
    fn dragging_rows_keeps_it_playing(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        let start = cx.debug_bounds("track-row-0").unwrap().center();
        let end = cx.debug_bounds("track-row-2").unwrap().bottom_left()
            + gpui::point(gpui::px(40.), gpui::px(-4.));
        cx.simulate_keystrokes("home");
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + gpui::point(gpui::px(0.), gpui::px(8.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(files(&view, cx), ["2.wav", "3.wav", "1.wav"]);
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(look(&view, cx, 2), PreviewLook::Playing);
    }

    #[gpui::test]
    fn space_previews_and_pauses_the_focused_row(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("home ctrl-down space");
        assert_eq!(fake.sounding(), [path(2)]);
        assert_eq!(selected(&view, cx), [1]);
        cx.simulate_keystrokes("space");
        assert_eq!(fake.paused(), [path(2)]);
        cx.simulate_keystrokes("space");
        assert_eq!(fake.sounding(), [path(2)]);
    }

    #[gpui::test]
    fn space_on_a_row_without_a_button_does_nothing(cx: &mut TestAppContext) {
        let (_view, cx, fake) = with_tracks(cx, vec![ReadState::Reading, ready(180, 2)]);
        cx.simulate_keystrokes("home space");
        assert!(fake.asked().is_empty());
    }

    fn right_click_row(cx: &mut VisualTestContext, ix: usize) {
        let row = cx.debug_bounds(leak(format!("track-row-{ix}"))).unwrap();
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    /// The track context menu's first entries, as "Label SHORTCUT".
    fn menu_top(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |this, _| {
            this.track_menu_items()
                .entries()
                .iter()
                .take(3)
                .map(|entry| match entry {
                    burnarr_ui::MenuEntry::Separator => "--".to_owned(),
                    burnarr_ui::MenuEntry::Item(item) => match item.shortcut_text() {
                        Some(keys) => format!("{} {keys}", item.label()),
                        None => item.label().to_string(),
                    },
                })
                .collect()
        })
    }

    #[gpui::test]
    fn the_context_menus_preview_item_acts_on_the_right_clicked_row(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("ctrl-a");
        // All three are selected; the right-clicked one previews.
        right_click_row(cx, 1);
        assert_eq!(
            menu_top(&view, cx),
            ["Preview SPACE", "--", "Track details… F2"]
        );
        click(cx, "menu-item-Preview");
        assert_eq!(fake.sounding(), [path(2)]);
        assert_eq!(selected(&view, cx), [1, 2, 3]);

        right_click_row(cx, 1);
        assert_eq!(menu_top(&view, cx)[0], "Pause preview SPACE");
        click(cx, "menu-item-Pause preview");
        assert_eq!(fake.paused(), [path(2)]);
    }

    #[gpui::test]
    fn the_menus_preview_item_is_off_for_a_row_without_a_button(cx: &mut TestAppContext) {
        let (view, cx, fake) = with_tracks(
            cx,
            vec![
                ReadState::Reading,
                ReadState::Error(ReadError::Missing),
                ReadState::Error(ReadError::Unreadable),
            ],
        );
        let reason = |item: &burnarr_ui::MenuItem| item.disabled_reason().map(|r| r.to_string());
        let item = |view: &Entity<MainWindow>, cx: &mut VisualTestContext| {
            view.read_with(cx, |this, _| match &this.track_menu_items().entries()[0] {
                burnarr_ui::MenuEntry::Item(item) => item.clone(),
                _ => panic!("Preview first"),
            })
        };
        right_click_row(cx, 0);
        let reading = item(&view, cx);
        assert!(reading.is_disabled());
        assert_eq!(
            reason(&reading).as_deref(),
            Some("Still reading this track")
        );
        cx.simulate_keystrokes("escape");
        right_click_row(cx, 2);
        let unreadable = item(&view, cx);
        assert!(unreadable.is_disabled());
        assert_eq!(reason(&unreadable).as_deref(), Some("Can't read this file"));
        cx.simulate_keystrokes("escape");
        right_click_row(cx, 1);
        let missing = item(&view, cx);
        assert!(missing.is_disabled());
        assert_eq!(reason(&missing).as_deref(), Some("File not found"));
        click(cx, "menu-item-Preview");
        assert!(fake.asked().is_empty());
    }

    #[gpui::test]
    fn no_audio_output_says_so_and_the_next_preview_clears_it(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        let fake = fake.refusing(PreviewError::NoOutput);
        click(cx, "preview-0");
        assert!(fake.sounding().is_empty());
        assert_eq!(look(&view, cx, 0), PreviewLook::Rest);
        let says = "Can't preview · no audio output found. Connect speakers or headphones.";
        assert_eq!(failure(&view, cx).as_deref(), Some(says));
        assert!(shown(cx, leak(format!("deck-text: {says}"))));
        assert!(!shown(cx, "problem-alert"), "no error row");

        fake.accept();
        click(cx, "preview-1");
        assert_eq!(fake.sounding(), [path(2)]);
        assert_eq!(failure(&view, cx), None);
    }

    #[gpui::test]
    fn a_file_that_stops_partway_stops_the_preview_and_says_so(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-1");
        fake.fail(PreviewError::StoppedPartway);
        tick(cx);
        assert!(view.read_with(cx, |this, _| this.previews.now.is_none()));
        assert_eq!(look(&view, cx, 1), PreviewLook::Rest);
        assert_eq!(
            failure(&view, cx).as_deref(),
            Some(
                "Can't preview · 2.wav stopped partway through. Replace its file if it's damaged."
            )
        );
        assert!(!shown(cx, "problem-alert"), "the row isn't an error row");
        assert!(prompting_none(cx));
    }

    #[gpui::test]
    fn the_output_going_away_stops_the_preview_and_says_so(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.fail(PreviewError::OutputLost);
        tick(cx);
        assert_eq!(
            failure(&view, cx).as_deref(),
            Some("Can't preview · the audio output went away. Reconnect it and press ▶.")
        );
    }

    #[gpui::test]
    fn no_output_found_after_starting_stops_the_preview_and_says_so(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.fail(PreviewError::NoOutput);
        tick(cx);
        assert_eq!(look(&view, cx, 0), PreviewLook::Rest);
        assert_eq!(
            failure(&view, cx).as_deref(),
            Some("Can't preview · no audio output found. Connect speakers or headphones.")
        );
    }

    #[gpui::test]
    fn a_file_gone_when_it_starts_says_so_and_its_row_says_why(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        let _fake = fake.refusing(PreviewError::Missing);
        click(cx, "preview-0");
        assert_eq!(
            failure(&view, cx).as_deref(),
            Some("Can't preview · can't read 1.wav. Its row says what's wrong.")
        );
    }

    fn prompting_none(cx: &mut VisualTestContext) -> bool {
        !cx.update(|window, _| window.has_active_prompt())
    }

    #[test]
    fn the_button_is_named_for_what_it_does() {
        assert_eq!(
            preview_label("Neon Highway", PreviewLook::Rest),
            "Preview Neon Highway"
        );
        assert_eq!(
            preview_label("Neon Highway", PreviewLook::Paused),
            "Preview Neon Highway"
        );
        assert_eq!(
            preview_label("Neon Highway", PreviewLook::Playing),
            "Pause preview"
        );
    }
}
