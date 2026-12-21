//! The Burn dialog over the main window, opened by the Burn button and the
//! `Burn` action (Disc › Burn…, Ctrl+B; see `menus.rs`). While the dialog
//! is open the project can't change: the dialog sits beside the window's
//! content rather than inside it, so the main window's shortcuts don't
//! reach it, the menus are inert, and drops are ignored.

use std::path::PathBuf;
use std::sync::Arc;

use burnarr_burn::{Activity, BurnSnapshot, Desktop, DriveList, default_cache_root};
use burnarr_project::ReadState;
use burnarr_ui::Alert;
use gpui::{
    ClickEvent, Context, IntoElement, PromptButton, PromptLevel, SharedString, Window, div,
    prelude::*,
};

use super::MainWindow;
use crate::burn_dialog::{BurnDialog, BurnDialogEvent};

/// The danger confirm for closing the window once the drive has the disc.
const CONFIRM_CLOSE: &str = "Stop burning and close?";
const CONFIRM_CLOSE_DETAIL: &str = "This CD-R will be unusable.";
const STOP_AND_CLOSE: usize = 0;

/// The interrupted-burn alert's title and body, for drive `letter`.
pub(super) fn interrupted_copy(letter: &str) -> (String, String) {
    (
        "The last burn was interrupted · that CD-R can't be used".to_owned(),
        format!("If drive {letter} stays busy, eject the disc."),
    )
}

/// Hears each of a burn's events on the burn's thread, after the dialog
/// has been sent it: tests hold the thread with it.
#[cfg(test)]
pub type Observer = Arc<dyn Fn(&burnarr_burn::BurnEvent) + Send + Sync>;

/// Where burns go and where they cache their audio: swapped in tests.
#[derive(Clone)]
pub struct BurnSetup {
    pub drives: Arc<dyn DriveList>,
    pub cache_root: PathBuf,
    #[cfg(test)]
    pub observer: Option<Observer>,
}

impl BurnSetup {
    /// The app's drives (see [`burnarr_burn::drives`]) and `%TEMP%\burnarr`.
    pub fn system() -> Self {
        Self {
            drives: burnarr_burn::drives(),
            cache_root: default_cache_root(),
            #[cfg(test)]
            observer: None,
        }
    }
}

/// The desktop integration for `window`: hooked to its native window when
/// there is one (a Win32 `HWND`), detached otherwise (and in tests).
pub(super) fn desktop(window: &Window) -> Desktop {
    Desktop::for_window(hwnd(window))
}

/// The window's Win32 `HWND`, if it has one.
#[cfg(windows)]
fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        })
}

/// Off Windows there's no `HWND`, so the desktop integration is detached.
#[cfg(not(windows))]
fn hwnd(_: &Window) -> Option<isize> {
    None
}

impl MainWindow {
    #[cfg(test)]
    pub fn desktop(&self) -> &Desktop {
        &self.desktop
    }

    /// Shows the burn's progress on the desktop: what holds off shutdown
    /// and sleep, and the taskbar button.
    fn show_on_desktop(&self, window: &Window, cx: &gpui::App) {
        let (activity, burn) = match &self.burn_dialog {
            Some(dialog) => {
                let dialog = dialog.read(cx);
                (dialog.activity(), dialog.session_end())
            }
            None => (Activity::Idle, None),
        };
        self.desktop.show(activity, burn, window.is_window_active());
    }

    /// Uses `setup` for burning instead of the system's drives and cache.
    #[cfg(test)]
    pub fn with_burn_setup(mut self, setup: BurnSetup) -> Self {
        self.burn_setup = setup;
        self
    }

    #[cfg(test)]
    pub fn burn_dialog(&self) -> Option<&gpui::Entity<BurnDialog>> {
        self.burn_dialog.as_ref()
    }

    /// Whether the Burn dialog is open, so the project mustn't change.
    pub(super) fn is_locked(&self) -> bool {
        self.burn_dialog.is_some()
    }

    /// Whether a cancelled burn is waiting for the drive to let go: the
    /// window can't close until it has.
    pub(super) fn is_stopping(&self, cx: &gpui::App) -> bool {
        self.burn_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.read(cx).is_stopping())
    }

    /// Startup found that the last burn, to drive `letter`, was cut off
    /// while writing: says so until dismissed.
    pub fn report_interrupted_burn(&mut self, letter: SharedString, cx: &mut Context<Self>) {
        self.interrupted = Some(letter);
        cx.notify();
    }

    /// The interrupted-burn alert, while there is one.
    pub(super) fn interrupted_alert(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (title, body) = interrupted_copy(self.interrupted.as_ref()?);
        Some(
            div()
                .debug_selector(|| "interrupted-alert".into())
                .flex_none()
                .child(Alert::warn(title).body(body).on_dismiss(
                    "dismiss-interrupted",
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.interrupted = None;
                        cx.notify();
                    }),
                )),
        )
    }

    /// The window is closing: deals with a burn first. Setup, Done and
    /// Failed need nothing, and Converting just stops. Once the drive has
    /// the disc, asks "Stop burning and close?"; Stop and close stops the
    /// burn and closes once the drive has let go. Returns whether closing
    /// can go on now.
    pub(super) fn leave_burn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.burn_dialog.clone() else {
            return true;
        };
        if dialog.update(cx, |dialog, cx| dialog.leave(window, cx)) {
            return true;
        }
        let answer = window.prompt(
            PromptLevel::Critical,
            CONFIRM_CLOSE,
            Some(CONFIRM_CLOSE_DETAIL),
            &[
                PromptButton::ok("Stop and close"),
                PromptButton::cancel("Keep burning"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                let Some(dialog) = this.burn_dialog.clone() else {
                    return;
                };
                if answer != Ok(STOP_AND_CLOSE) {
                    let focus = dialog.read(cx).focus_handle();
                    window.focus(&focus, cx);
                    return;
                }
                dialog.update(cx, |dialog, cx| dialog.stop(cx));
                if dialog.read(cx).is_stopping() {
                    this.close_after_burn = true;
                } else {
                    // The burn ended while the question was up.
                    this.close(window, cx);
                }
            })
            .ok();
        })
        .detach();
        false
    }

    /// Burn and Ctrl+B: opens the Burn dialog on a snapshot of the
    /// project, unless Burn is off.
    pub(super) fn open_burn_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_locked() {
            return;
        }
        let Ok(snapshot) = BurnSnapshot::new(&self.project) else {
            return;
        };
        let title = self.header_title();
        let setup = self.burn_setup.clone();
        let dialog = cx.new(|cx| BurnDialog::new(title, snapshot, setup, cx));
        cx.subscribe_in(
            &dialog,
            window,
            |this, dialog, event, window, cx| match event {
                BurnDialogEvent::Closed => {
                    // A track that couldn't be converted is an error row now.
                    if let Some((id, error)) = dialog.read(cx).unreadable_track() {
                        this.project.set_read_state(id, ReadState::Error(error));
                    }
                    // Dropping the dialog drops its burn, which deletes the cache.
                    this.burn_dialog = None;
                    this.show_on_desktop(window, cx);
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                // Stop and close: the drive has stopped, so closing goes on.
                BurnDialogEvent::Ended => {
                    if std::mem::take(&mut this.close_after_burn) {
                        this.close(window, cx);
                    }
                }
            },
        )
        .detach();
        // Every change of phase or progress notifies.
        cx.observe_in(&dialog, window, |this, _, window, cx| {
            this.show_on_desktop(window, cx)
        })
        .detach();
        let focus = dialog.read(cx).focus_handle();
        window.focus(&focus, cx);
        self.burn_dialog = Some(dialog);
        // Nothing previews over the Burn dialog.
        self.stop_preview(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::Duration;

    use burnarr_burn::{
        Activity, Badge, BurnEvent, BusyReason, DiscStatus, DriveError, Effects, FakeDrive,
        FakeDrives, Footer, Taskbar, WriteSpeed,
    };
    use burnarr_project::{AlbumTitle, GapMode, Length, ReadError, TrackInfo};
    use gpui::{
        ExternalPaths, FileDropEvent, Modifiers, MouseButton, Task, TestAppContext,
        VisualTestContext, px,
    };

    use super::super::{PickTracks, TrackIo};
    use super::Observer;
    use super::*;
    use crate::burn_dialog::Phase;

    /// A folder of its own under the temp folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("burnarr-ui-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Five seconds of 44.1 kHz stereo: long enough to burn.
    const FRAMES: u64 = 5 * 44_100;

    /// Writes a 44.1 kHz 16-bit stereo WAV of silence.
    fn write_wav(path: &Path) {
        let data = FRAMES as u32 * 4;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        // PCM, 2 channels, 44.1 kHz, 4 bytes a frame, 16 bits.
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&44_100u32.to_le_bytes());
        bytes.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        bytes.resize(bytes.len() + data as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    struct Burnable {
        dir: TempDir,
        drive: FakeDrive,
        picks: Rc<Cell<usize>>,
    }

    /// A main window whose Ctrl+O adds `tracks` WAV files that read as 5 s
    /// long, burning to one fake drive E:.
    fn open<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
        tracks: usize,
    ) -> (
        gpui::Entity<MainWindow>,
        &'a mut VisualTestContext,
        Burnable,
    ) {
        let drive = FakeDrive::new("E:", "Fake Writer").with_step(2_000);
        open_with(cx, name, tracks, vec![drive], None)
    }

    /// Holds the burn's thread at the first event `at` picks, once the
    /// dialog has been sent it, until the returned sender sends or drops.
    fn hold_at(at: fn(&BurnEvent) -> bool) -> (Observer, std::sync::mpsc::Sender<()>) {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Mutex::new(Some(held));
        let observer: Observer = Arc::new(move |event: &BurnEvent| {
            if at(event)
                && let Some(held) = held.lock().unwrap().take()
            {
                held.recv().ok();
            }
        });
        (observer, release)
    }

    /// [`open`], burning to `drives` (the first is `Burnable::drive`, or an
    /// unused fake when there are none), with `observer` hearing every event.
    fn open_with<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
        tracks: usize,
        drives: Vec<FakeDrive>,
        observer: Option<Observer>,
    ) -> (
        gpui::Entity<MainWindow>,
        &'a mut VisualTestContext,
        Burnable,
    ) {
        let dir = TempDir::new(name);
        let paths: Vec<PathBuf> = (1..=tracks)
            .map(|n| {
                let path = dir.0.join(format!("{n:02}.wav"));
                write_wav(&path);
                path
            })
            .collect();
        let picks = Rc::new(Cell::new(0));
        let count = picks.clone();
        let pick_tracks: PickTracks = Rc::new(move |_, _| {
            count.set(count.get() + 1);
            Task::ready(Some(paths.clone()))
        });
        let io = TrackIo {
            pick_tracks,
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: Rc::new(|_, _| {
                Task::ready(ReadState::Ready(TrackInfo {
                    title: None,
                    artist: None,
                    length: Length::new(FRAMES, 44_100),
                    channels: 2,
                }))
            }),
        };
        let drive = drives
            .first()
            .cloned()
            .unwrap_or_else(|| FakeDrive::new("Z:", "Unused"));
        let setup = BurnSetup {
            drives: Arc::new(FakeDrives(drives)),
            cache_root: dir.0.join("cache"),
            observer,
        };
        cx.update(|cx| {
            super::super::bind_keys(cx);
            burnarr_ui::bind_modal_keys(cx);
            burnarr_ui::bind_menu_keys(cx);
            burnarr_ui::install_prompts(cx);
        });
        let (view, cx) =
            cx.add_window_view(|window, cx| MainWindow::new(io, window, cx).with_burn_setup(setup));
        cx.simulate_resize(gpui::size(px(1280.), px(800.)));
        cx.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (view, cx, Burnable { dir, drive, picks })
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} on screen"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn phase(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<Phase> {
        view.read_with(cx, |this, cx| {
            this.burn_dialog()
                .map(|dialog| dialog.read(cx).phase().clone())
        })
    }

    /// Lets the burn's thread run until the dialog reaches a result.
    fn wait_for_result(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Phase {
        wait_for(view, cx, |phase| {
            matches!(phase, Phase::Done(_) | Phase::Failed(_))
        })
    }

    /// Lets the burn's thread run until the dialog's phase is one `until`
    /// picks.
    fn wait_for(
        view: &gpui::Entity<MainWindow>,
        cx: &mut VisualTestContext,
        until: fn(&Phase) -> bool,
    ) -> Phase {
        for _ in 0..1_000 {
            cx.executor().advance_clock(crate::burn_dialog::FRAME);
            cx.run_until_parked();
            match phase(view, cx) {
                Some(phase) if until(&phase) => return phase,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("the burn didn't get there: {:?}", phase(view, cx));
    }

    /// Clicks a prompt's answer.
    fn answer(cx: &mut VisualTestContext, label: &str) {
        let selector: &'static str = Box::leak(format!("prompt-{label}").into_boxed_str());
        click(cx, selector);
        cx.run_until_parked();
    }

    /// The folders left in the cache root, waiting a while for them to go.
    fn caches_left(root: &Path) -> usize {
        std::fs::read_dir(root).map_or(0, |dir| dir.count())
    }

    fn dialog<R>(
        view: &gpui::Entity<MainWindow>,
        cx: &mut VisualTestContext,
        read: impl FnOnce(&BurnDialog) -> R,
    ) -> R {
        view.read_with(cx, |this, cx| read(this.burn_dialog().unwrap().read(cx)))
    }

    fn footer(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Footer {
        dialog(view, cx, |d| d.footer())
    }

    fn badges(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<Option<Badge>> {
        dialog(view, cx, |d| d.badges())
    }

    /// Lets the next status poll run.
    fn next_poll(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(crate::burn_dialog::POLL);
        cx.run_until_parked();
    }

    fn reason(text: &str) -> Footer {
        Footer::Reason(text.into())
    }

    #[gpui::test]
    fn each_drive_shows_its_badge_and_the_chosen_ones_reason(cx: &mut TestAppContext) {
        let drives = vec![
            FakeDrive::new("E:", "USB Slim Writer").with_statuses([DiscStatus::NoDisc]),
            FakeDrive::new("F:", "Internal").with_statuses([DiscStatus::Busy(
                BusyReason::InUseBy(Some("Windows Media Player".into())),
            )]),
            FakeDrive::new("G:", "External").with_statuses([DiscStatus::NotBlank]),
        ];
        let (view, cx, _burnable) = open_with(cx, "badges", 1, drives, None);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();

        assert_eq!(
            badges(&view, cx),
            [
                Some(Badge::NoDisc),
                Some(Badge::Busy),
                Some(Badge::NotBlank)
            ]
        );
        assert_eq!(footer(&view, cx), reason("Insert a blank CD-R in drive E:"));
        assert!(cx.debug_bounds("burn-footer").is_some());

        click(cx, "burn-drive-1");
        assert_eq!(
            footer(&view, cx),
            reason("Drive F: is in use by Windows Media Player · close it to burn here")
        );
        // Burn is off while a reason shows.
        click(cx, "burn-start");
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
    }

    #[gpui::test]
    fn with_no_drives_setup_asks_for_one(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open_with(cx, "no-drives", 1, vec![], None);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();

        assert!(cx.debug_bounds("burn-no-drive").is_some());
        assert_eq!(
            footer(&view, cx),
            reason("Connect a drive that can burn CDs")
        );
    }

    #[gpui::test]
    fn the_first_ready_drive_is_chosen_and_its_disc_is_checked(cx: &mut TestAppContext) {
        let drives = vec![
            FakeDrive::new("E:", "Empty").with_statuses([DiscStatus::NoDisc]),
            FakeDrive::new("F:", "Ready"),
        ];
        let (view, cx, _burnable) = open_with(cx, "ready", 2, drives, None);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();

        // 2 × 5 s gapless is 750 sectors + the pregap: 00:12. The fake's
        // 80-minute CD-R holds 359,846 + 150 sectors: 79:47 spare.
        assert_eq!(dialog(&view, cx, |d| d.chosen()), Some(1));
        assert_eq!(
            footer(&view, cx),
            Footer::Fits("00:12 fits on this disc · 79:47 spare".into())
        );
    }

    #[gpui::test]
    fn a_disc_too_small_for_the_project_turns_burn_off(cx: &mut TestAppContext) {
        let drives = vec![FakeDrive::new("E:", "Small").with_free_sectors(600)];
        let (view, cx, burnable) = open_with(cx, "misfit", 2, drives, None);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();

        assert_eq!(
            footer(&view, cx),
            reason("This disc holds 00:10 · the project needs 00:12")
        );
        click(cx, "burn-start");
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
        assert!(burnable.drive.written().is_none());
    }

    #[gpui::test]
    fn drive_status_is_polled_about_every_two_seconds_while_setup_is_open(cx: &mut TestAppContext) {
        let drives = vec![
            FakeDrive::new("E:", "Writer")
                .with_step(2_000)
                .with_statuses([DiscStatus::NoDisc, DiscStatus::Ready { rewritable: false }]),
        ];
        let (view, cx, burnable) = open_with(cx, "poll", 1, drives, None);
        cx.simulate_keystrokes("ctrl-o");
        assert_eq!(burnable.drive.status_reads(), 0, "not polled before setup");
        click(cx, "burn");
        cx.run_until_parked();
        assert_eq!(burnable.drive.status_reads(), 1);
        assert_eq!(badges(&view, cx), [Some(Badge::NoDisc)]);

        // A disc goes in.
        next_poll(cx);
        assert_eq!(burnable.drive.status_reads(), 2);
        assert_eq!(badges(&view, cx), [Some(Badge::Ready)]);
        assert!(footer(&view, cx).reason().is_none());

        // Burning: setup is gone, and so is the polling.
        click(cx, "burn-start");
        wait_for_result(&view, cx);
        let reads = burnable.drive.status_reads();
        next_poll(cx);
        next_poll(cx);
        assert_eq!(burnable.drive.status_reads(), reads);
    }

    #[gpui::test]
    fn polling_stops_when_setup_closes(cx: &mut TestAppContext) {
        let (_view, cx, burnable) = open(cx, "poll-close", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();
        click(cx, "burn-cancel");
        let reads = burnable.drive.status_reads();

        next_poll(cx);
        next_poll(cx);

        assert_eq!(burnable.drive.status_reads(), reads);
    }

    #[gpui::test]
    fn write_speed_offers_max_then_each_speed_with_the_slowest_safest(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "speed", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        cx.run_until_parked();

        assert_eq!(
            dialog(&view, cx, |d| d.speed_labels()),
            ["MAX", "24×", "16×", "12×", "8×", "4× · safest"].map(String::from)
        );
        click(cx, "burn-speed");
        click(cx, "burn-speed-option-5");
        assert!(cx.debug_bounds("burn-speed-option-0").is_none(), "closed");
        click(cx, "burn-start");
        wait_for_result(&view, cx);

        assert_eq!(
            burnable.drive.written().unwrap().speed,
            WriteSpeed::SectorsPerSecond(300)
        );
    }

    /// A key down and up: a focused control clicks on the key's release.
    fn press(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn setup_works_from_the_keyboard(cx: &mut TestAppContext) {
        let drives = vec![FakeDrive::new("E:", "One"), FakeDrive::new("F:", "Two")];
        let (view, cx, _burnable) = open_with(cx, "keyboard", 1, drives.clone(), None);
        cx.simulate_keystrokes("ctrl-o");
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        assert_eq!(dialog(&view, cx, |d| d.chosen()), Some(0));

        // Tab reaches the chosen drive; the arrows choose another.
        cx.simulate_keystrokes("tab down");
        assert_eq!(dialog(&view, cx, |d| d.chosen()), Some(1));
        cx.simulate_keystrokes("up");
        assert_eq!(dialog(&view, cx, |d| d.chosen()), Some(0));
        cx.run_until_parked();

        // Then the write speed, where the arrows pick a speed.
        cx.simulate_keystrokes("tab down down up");
        assert_eq!(dialog(&view, cx, |d| d.speed()), 1);
        // Enter opens its list and closes it again.
        press(cx, "enter");
        assert!(cx.debug_bounds("burn-speed-option-0").is_some(), "open");
        press(cx, "enter");
        assert!(cx.debug_bounds("burn-speed-option-0").is_none(), "closed");

        // Then Eject when done, which Space unticks.
        cx.simulate_keystrokes("tab");
        press(cx, "space");
        assert!(!dialog(&view, cx, |d| d.eject()));

        // Then Write CD-Text, the same way.
        cx.simulate_keystrokes("tab");
        press(cx, "space");
        assert!(!dialog(&view, cx, |d| d.writes_cd_text()));

        // Then Cancel, then Burn, which Enter presses.
        cx.simulate_keystrokes("tab tab");
        press(cx, "enter");
        wait_for_result(&view, cx);
        assert_eq!(
            drives[0].written().map(|w| w.speed),
            Some(WriteSpeed::SectorsPerSecond(1800))
        );
        assert_eq!(drives[0].ejects(), 0);
    }

    #[gpui::test]
    fn write_speed_is_max_unless_changed(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "speed-max", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");
        wait_for_result(&view, cx);

        assert_eq!(burnable.drive.written().unwrap().speed, WriteSpeed::Max);
    }

    #[gpui::test]
    fn eject_when_done_is_ticked_and_ejects_after_success(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "eject", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        assert!(dialog(&view, cx, |d| d.eject()));

        click(cx, "burn-start");
        wait_for_result(&view, cx);

        assert_eq!(burnable.drive.ejects(), 1);
    }

    #[gpui::test]
    fn eject_when_done_can_be_unticked_and_isnt_remembered(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "no-eject", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-eject");
        assert!(!dialog(&view, cx, |d| d.eject()));
        click(cx, "burn-start");
        wait_for_result(&view, cx);
        assert_eq!(burnable.drive.ejects(), 0);

        click(cx, "burn-back");
        click(cx, "burn");

        assert!(dialog(&view, cx, |d| d.eject()), "ticked again");
    }

    #[gpui::test]
    fn the_burn_button_opens_the_dialog_with_the_projects_summary(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "opens", 2);
        cx.simulate_keystrokes("ctrl-o");

        click(cx, "burn");

        assert_eq!(phase(&view, cx), Some(Phase::Setup));
        let summary = view.read_with(cx, |this, cx| {
            this.burn_dialog().unwrap().read(cx).summary().to_owned()
        });
        assert_eq!(summary, "2 TRK · 00:12 · GAPLESS");
        assert!(cx.debug_bounds("burn-summary").is_some());
        assert!(cx.debug_bounds("burn-drive-0").is_some());
    }

    /// Opens the Burn dialog on one track titled `title`, burning to `drive`.
    fn open_titled<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
        title: &str,
        drive: &FakeDrive,
    ) -> (
        gpui::Entity<MainWindow>,
        &'a mut VisualTestContext,
        Burnable,
    ) {
        let (view, cx, burnable) = open_with(cx, name, 1, vec![drive.clone()], None);
        cx.simulate_keystrokes("ctrl-o");
        view.update(cx, |this, _| {
            this.project
                .set_album_title(AlbumTitle::parse(title).unwrap())
        });
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
        (view, cx, burnable)
    }

    #[gpui::test]
    fn the_summary_well_shows_the_album_title(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "Fake Writer");
        let (view, cx, _burnable) = open_titled(cx, "titled", "Road Trip '26", &drive);
        assert_eq!(dialog(&view, cx, |d| d.title().to_owned()), "Road Trip '26");
    }

    #[gpui::test]
    fn a_saved_projects_summary_well_prefers_the_album_title_to_the_files_name(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, _burnable) = open(cx, "titled-saved", 1);
        cx.simulate_keystrokes("ctrl-o");
        view.update(cx, |this, _| this.file = Some("Summer mix.burn".into()));
        cx.simulate_keystrokes("ctrl-b");
        assert_eq!(dialog(&view, cx, |d| d.title().to_owned()), "Summer mix");
        cx.simulate_keystrokes("escape");

        view.update(cx, |this, _| {
            this.project
                .set_album_title(AlbumTitle::parse("Road Trip '26").unwrap())
        });
        cx.simulate_keystrokes("ctrl-b");
        assert_eq!(dialog(&view, cx, |d| d.title().to_owned()), "Road Trip '26");
    }

    const CANT_WRITE: &str =
        "This drive can't write CD-Text · titles and artists won't be on the disc";

    #[gpui::test]
    fn a_drive_that_cant_write_cd_text_says_so_and_still_burns(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "P and Q only")
            .with_step(2_000)
            .without_cd_text();
        let (view, cx, _burnable) = open_titled(cx, "pq-only", "Road Trip '26", &drive);

        assert!(cx.debug_bounds("burn-cd-text-note").is_some());
        assert_eq!(dialog(&view, cx, |d| d.cd_text_note()), Some(CANT_WRITE));
        assert!(matches!(footer(&view, cx), Footer::Fits(_)));
        click(cx, "burn-start");
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
    }

    #[gpui::test]
    fn with_only_file_names_there_is_no_note_and_the_drive_isnt_asked(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "P and Q only").without_cd_text();
        let (_view, cx, _burnable) = open_titled(cx, "untitled", "", &drive);
        assert!(cx.debug_bounds("burn-cd-text-note").is_none());
        assert_eq!(drive.cd_text_asks(), 0);
    }

    #[gpui::test]
    fn a_drive_that_can_write_cd_text_or_doesnt_say_shows_no_note(cx: &mut TestAppContext) {
        let drives = [
            FakeDrive::new("E:", "Fake Writer"),
            FakeDrive::new("F:", "Silent").silent_about_cd_text(),
        ];
        for drive in drives {
            let (_view, cx, _burnable) = open_titled(cx, "takes", "Road Trip '26", &drive);
            assert_eq!(drive.cd_text_asks(), 1);
            assert!(cx.debug_bounds("burn-cd-text-note").is_none());
        }
    }

    /// Adds 99 tracks tagged with more than a disc's CD-Text holds, then
    /// opens the Burn dialog on them.
    fn open_on_long_tags(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) {
        view.update(cx, |this, _| {
            let ids = this
                .project
                .add((1..=99).map(|n| PathBuf::from(format!("D:/Mix/{n:02}.flac"))));
            for id in ids {
                this.project.set_read_state(
                    id,
                    ReadState::Ready(TrackInfo {
                        title: Some("t".repeat(80)),
                        artist: Some("a".repeat(80)),
                        length: Length::new(FRAMES, 44_100),
                        channels: 2,
                    }),
                );
            }
        });
        cx.simulate_keystrokes("ctrl-b");
        cx.run_until_parked();
    }

    #[gpui::test]
    fn shortened_titles_and_artists_are_noted_unless_the_drive_cant_write_them(
        cx: &mut TestAppContext,
    ) {
        let shortened = "Some titles and artists will be shortened to fit on the disc";
        for (drive, note) in [
            (FakeDrive::new("E:", "Fake Writer"), shortened),
            (
                FakeDrive::new("F:", "Silent").silent_about_cd_text(),
                shortened,
            ),
            (
                FakeDrive::new("G:", "P and Q only").without_cd_text(),
                CANT_WRITE,
            ),
        ] {
            let (view, cx, _burnable) = open_with(cx, "shortened", 0, vec![drive], None);
            open_on_long_tags(&view, cx);
            assert_eq!(dialog(&view, cx, |d| d.cd_text_note()), Some(note));
            assert!(cx.debug_bounds("burn-cd-text-note").is_some());
            assert!(matches!(footer(&view, cx), Footer::Fits(_)));

            click(cx, "burn-cd-text");
            assert!(cx.debug_bounds("burn-cd-text-note").is_none(), "unticked");
        }
    }

    #[gpui::test]
    fn write_cd_text_can_be_unticked_and_isnt_remembered(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "P and Q only")
            .with_step(2_000)
            .without_cd_text();
        let (view, cx, _burnable) = open_titled(cx, "no-cd-text", "Road Trip '26", &drive);
        assert!(dialog(&view, cx, |d| d.writes_cd_text()), "ticked");

        click(cx, "burn-cd-text");
        assert!(!dialog(&view, cx, |d| d.writes_cd_text()));
        assert!(cx.debug_bounds("burn-cd-text-note").is_none());
        click(cx, "burn-start");
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
        // Left out because it wasn't wanted, so nothing is missing.
        assert!(cx.debug_bounds("burn-done-note").is_none());

        click(cx, "burn-back");
        click(cx, "burn");
        assert!(dialog(&view, cx, |d| d.writes_cd_text()), "ticked again");
    }

    #[gpui::test]
    fn with_write_cd_text_unticked_the_drive_gets_none(cx: &mut TestAppContext) {
        for (ticked, name) in [(true, "ticked"), (false, "unticked")] {
            let drive = FakeDrive::new("E:", "Fake Writer").with_step(2_000);
            let (view, cx, _burnable) = open_titled(cx, name, "Road Trip '26", &drive);
            if !ticked {
                click(cx, "burn-cd-text");
            }
            click(cx, "burn-start");
            wait_for_result(&view, cx);
            assert_eq!(drive.written().unwrap().cd_text.is_some(), ticked);
        }
    }

    #[gpui::test]
    fn a_drive_is_asked_about_cd_text_only_once_there_is_some_to_write(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "P and Q only")
            .without_cd_text()
            .with_statuses([DiscStatus::NoDisc, DiscStatus::Ready { rewritable: false }]);
        let (view, cx, _burnable) = open_titled(cx, "asked-late", "Road Trip '26", &drive);
        click(cx, "burn-cd-text");
        next_poll(cx);
        assert!(matches!(footer(&view, cx), Footer::Fits(_)), "disc read");
        assert_eq!(drive.cd_text_asks(), 0, "unticked");

        click(cx, "burn-cd-text");
        cx.run_until_parked();
        assert_eq!(drive.cd_text_asks(), 1, "ticked");
        assert_eq!(dialog(&view, cx, |d| d.cd_text_note()), Some(CANT_WRITE));

        click(cx, "burn-cd-text");
        click(cx, "burn-cd-text");
        cx.run_until_parked();
        assert_eq!(drive.cd_text_asks(), 1, "never again");
    }

    #[gpui::test]
    fn ticking_write_cd_text_before_the_disc_is_read_doesnt_ask_the_drive(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "Fake Writer").with_statuses([DiscStatus::NoDisc]);
        let (_view, cx, _burnable) = open_titled(cx, "asked-early", "Road Trip '26", &drive);
        click(cx, "burn-cd-text");
        click(cx, "burn-cd-text");
        cx.run_until_parked();
        assert_eq!(drive.cd_text_asks(), 0);
    }

    #[gpui::test]
    fn polling_never_asks_about_cd_text(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "P and Q only").without_cd_text();
        let (_view, cx, _burnable) = open_titled(cx, "cd-text-polls", "Road Trip '26", &drive);
        let reads = drive.status_reads();
        next_poll(cx);
        next_poll(cx);
        assert!(drive.status_reads() >= reads + 2);
        assert_eq!(drive.cd_text_asks(), 1);
    }

    #[gpui::test]
    fn each_drive_is_asked_about_cd_text_once_however_often_its_disc_is_checked(
        cx: &mut TestAppContext,
    ) {
        let ready = DiscStatus::Ready { rewritable: false };
        let changes = [
            ready.clone(),
            DiscStatus::NoDisc,
            ready.clone(),
            DiscStatus::NoDisc,
            ready,
        ];
        let drives = [
            FakeDrive::new("E:", "Fake Writer"),
            FakeDrive::new("F:", "P and Q only").without_cd_text(),
            FakeDrive::new("G:", "Silent").silent_about_cd_text(),
        ];
        for drive in drives {
            let drive = drive.with_statuses(changes.clone());
            let (view, cx, _burnable) = open_titled(cx, "asked-once", "Road Trip '26", &drive);
            for _ in 1..changes.len() {
                next_poll(cx);
            }
            assert!(matches!(footer(&view, cx), Footer::Fits(_)), "checked");
            assert_eq!(drive.cd_text_asks(), 1, "{drive:?}");
        }
    }

    #[gpui::test]
    fn done_notes_titles_and_artists_that_werent_written(cx: &mut TestAppContext) {
        let drives = [
            FakeDrive::new("E:", "P and Q only").without_cd_text(),
            FakeDrive::new("F:", "Loses it").losing_cd_text(),
        ];
        for drive in drives {
            let drive = drive.with_step(2_000);
            let (view, cx, _burnable) = open_titled(cx, "title-lost", "Road Trip '26", &drive);
            click(cx, "burn-start");
            assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
            assert!(cx.debug_bounds("burn-done-note").is_some());
        }
    }

    #[gpui::test]
    fn done_has_no_note_when_the_cd_text_went_to_the_drive_or_there_was_none(
        cx: &mut TestAppContext,
    ) {
        let takes = FakeDrive::new("E:", "Fake Writer");
        let pq_only = FakeDrive::new("F:", "P and Q only").without_cd_text();
        for (title, drive) in [("Road Trip '26", takes), ("", pq_only)] {
            let drive = drive.with_step(2_000);
            let (view, cx, _burnable) = open_titled(cx, "no-done-note", title, &drive);
            click(cx, "burn-start");
            assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
            assert!(cx.debug_bounds("burn-done").is_some());
            assert!(cx.debug_bounds("burn-done-note").is_none());
        }
    }

    #[gpui::test]
    fn ctrl_b_opens_the_dialog(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "ctrl-b", 1);
        cx.simulate_keystrokes("ctrl-o");

        cx.simulate_keystrokes("ctrl-b");

        assert_eq!(phase(&view, cx), Some(Phase::Setup));
    }

    #[gpui::test]
    fn disc_burn_opens_the_dialog(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "menu", 1);
        cx.simulate_keystrokes("ctrl-o");

        click(cx, "menu-Disc");
        cx.run_until_parked();
        click(cx, "menu-item-Burn…");
        cx.run_until_parked();

        assert_eq!(phase(&view, cx), Some(Phase::Setup));
    }

    #[gpui::test]
    fn disc_burn_does_nothing_while_burn_is_off(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "menu-off", 0);

        cx.simulate_keystrokes("alt-d enter");
        cx.run_until_parked();

        assert_eq!(phase(&view, cx), None);
    }

    #[gpui::test]
    fn the_menus_are_inert_while_the_dialog_is_open(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "menu-inert", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");

        click(cx, "menu-File");
        cx.simulate_keystrokes("alt-f");
        cx.run_until_parked();

        assert!(cx.debug_bounds("menu-open-File").is_none());
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
    }

    #[gpui::test]
    fn burn_does_nothing_while_its_off(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "off", 0);

        click(cx, "burn");
        cx.simulate_keystrokes("ctrl-b");

        assert_eq!(phase(&view, cx), None);
    }

    #[gpui::test]
    fn burning_to_the_fake_drive_ends_on_done(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "done", 3);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");

        click(cx, "burn-start");
        let result = wait_for_result(&view, cx);

        let Phase::Done(done) = result else {
            panic!("expected Done, got {result:?}");
        };
        assert_eq!(done.message(), "3 tracks written on drive E:.");
        assert!(cx.debug_bounds("burn-done").is_some());
        assert!(cx.debug_bounds("burn-back").is_some());
        let written = burnable.drive.written().expect("the fake drive wrote");
        assert_eq!(written.tracks.len(), 3);
    }

    #[gpui::test]
    fn the_cache_lives_while_the_dialog_is_open_and_goes_when_it_closes(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "cache", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");
        wait_for_result(&view, cx);
        let cache = view
            .read_with(cx, |this, cx| {
                this.burn_dialog().unwrap().read(cx).cache_dir()
            })
            .expect("a cache");
        assert!(cache.starts_with(burnable.dir.0.join("cache")));
        assert!(cache.join("01.pcm").exists());

        click(cx, "burn-back");
        cx.run_until_parked();

        assert_eq!(phase(&view, cx), None);
        assert!(!cache.exists());
    }

    #[gpui::test]
    fn cancel_closes_the_dialog_before_burning(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "cancel", 1);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");

        click(cx, "burn-cancel");

        assert_eq!(phase(&view, cx), None);
        assert!(burnable.drive.written().is_none());
        // Escape closes it too.
        click(cx, "burn");
        cx.simulate_keystrokes("escape");
        assert_eq!(phase(&view, cx), None);
    }

    #[gpui::test]
    fn the_project_cant_change_while_the_dialog_is_open(cx: &mut TestAppContext) {
        let (view, cx, burnable) = open(cx, "locked", 2);
        cx.simulate_keystrokes("ctrl-o");
        let before = view.read_with(cx, |this, _| {
            (this.project().tracks().len(), this.project().gap_mode())
        });
        click(cx, "burn");

        // Shortcuts that add, remove, move or replace tracks.
        cx.simulate_keystrokes("ctrl-o ctrl-a delete alt-down ctrl-n");
        // Project properties, from its shortcuts and the meter's label below
        // the dialog.
        cx.simulate_keystrokes("ctrl-p alt-enter");
        if let Some(bounds) = cx.debug_bounds("capacity-label") {
            cx.simulate_click(bounds.center(), Modifiers::none());
        }
        assert!(cx.debug_bounds("properties-dialog").is_none());
        // A drop from Explorer.
        let over = gpui::point(px(300.), px(300.));
        cx.simulate_event(FileDropEvent::Entered {
            position: over,
            paths: ExternalPaths(vec![burnable.dir.0.join("01.wav")].into()),
        });
        cx.simulate_event(FileDropEvent::Submit { position: over });
        cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();

        assert_eq!(burnable.picks.get(), 1, "Ctrl+O did nothing");
        let after = view.read_with(cx, |this, _| {
            (this.project().tracks().len(), this.project().gap_mode())
        });
        assert_eq!(after, before);
        assert_eq!(before.1, GapMode::Gapless);
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
    }

    #[gpui::test]
    fn cancel_while_converting_goes_back_to_setup_without_asking(cx: &mut TestAppContext) {
        let (observer, release) = hold_at(|e| matches!(e, BurnEvent::Converting { .. }));
        let drive = FakeDrive::new("E:", "Fake Writer").with_step(2_000);
        let (view, cx, burnable) =
            open_with(cx, "cancel-converting", 2, vec![drive], Some(observer));
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");
        assert!(matches!(phase(&view, cx), Some(Phase::Converting { .. })));

        click(cx, "burn-cancel");
        cx.run_until_parked();

        assert!(
            !cx.update(|window, _| window.has_active_prompt()),
            "no confirm"
        );
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
        release.send(()).ok();
        view.update(cx, |this, cx| {
            this.burn_dialog()
                .unwrap()
                .update(cx, |dialog, _| dialog.wait_for_cancelled_burn())
        });
        assert_eq!(
            caches_left(&burnable.dir.0.join("cache")),
            0,
            "cache deleted"
        );
        assert!(
            burnable.drive.written().is_none(),
            "the disc wasn't touched"
        );
        // Nothing the stopped burn said afterwards reaches the dialog.
        for _ in 0..10 {
            cx.executor().advance_clock(crate::burn_dialog::FRAME);
            cx.run_until_parked();
        }
        assert_eq!(phase(&view, cx), Some(Phase::Setup));
        // Setup polls the drives again.
        let reads = burnable.drive.status_reads();
        next_poll(cx);
        next_poll(cx);
        assert!(burnable.drive.status_reads() > reads, "polling resumed");
    }

    /// Opens the dialog and burns to a slow drive, held at its first
    /// progress so a cancel lands mid-write. Release the sender to go on.
    fn writing<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
    ) -> (
        gpui::Entity<MainWindow>,
        &'a mut VisualTestContext,
        Burnable,
        std::sync::mpsc::Sender<()>,
    ) {
        let (observer, release) = hold_at(|e| matches!(e, BurnEvent::Writing { .. }));
        // The slowness knob: a real drive takes a while at each step.
        let drive = FakeDrive::new("E:", "Fake Writer")
            .with_step(1_000)
            .with_delay(Duration::from_millis(20));
        let (view, cx, burnable) = open_with(cx, name, 1, vec![drive], Some(observer));
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");
        wait_for(&view, cx, |p| matches!(p, Phase::Writing { .. }));
        (view, cx, burnable, release)
    }

    #[gpui::test]
    fn cancel_while_writing_asks_then_stops_and_fails_cancelled(cx: &mut TestAppContext) {
        let (view, cx, _burnable, release) = writing(cx, "cancel-writing");

        click(cx, "burn-cancel");
        cx.run_until_parked();
        assert!(
            cx.update(|window, _| window.has_active_prompt()),
            "a confirm"
        );
        assert!(
            cx.debug_bounds("prompt: Cancel this burn?").is_some(),
            "the danger confirm's question"
        );
        answer(cx, "Cancel burn");

        assert!(matches!(phase(&view, cx), Some(Phase::Stopping { .. })));
        assert!(cx.debug_bounds("burn-stopping").is_some());
        assert!(cx.debug_bounds("burn-cancel").is_none(), "nothing to click");
        assert!(cx.debug_bounds("close-disabled").is_some());
        assert!(!cx.simulate_close(), "closing does nothing");
        cx.simulate_keystrokes("escape");
        assert!(matches!(phase(&view, cx), Some(Phase::Stopping { .. })));

        release.send(()).ok();
        let result = wait_for_result(&view, cx);

        let Phase::Failed(failure) = result else {
            panic!("expected Failed, got {result:?}");
        };
        assert!(failure.is_cancelled());
        assert!(cx.debug_bounds("burn-failed").is_some());
        assert!(cx.debug_bounds("close-disabled").is_none());
    }

    #[gpui::test]
    fn keep_burning_carries_on_to_done(cx: &mut TestAppContext) {
        let (view, cx, _burnable, release) = writing(cx, "keep-burning");

        click(cx, "burn-cancel");
        cx.run_until_parked();
        answer(cx, "Keep burning");

        assert!(matches!(phase(&view, cx), Some(Phase::Writing { .. })));
        release.send(()).ok();
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
    }

    #[test]
    fn the_interrupted_alert_names_the_drive() {
        assert_eq!(
            interrupted_copy("E:"),
            (
                "The last burn was interrupted · that CD-R can't be used".to_owned(),
                "If drive E: stays busy, eject the disc.".to_owned()
            )
        );
    }

    #[gpui::test]
    fn an_interrupted_burn_is_reported_until_dismissed(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "interrupted", 1);
        assert!(cx.debug_bounds("interrupted-alert").is_none());

        view.update(cx, |this, cx| this.report_interrupted_burn("G:".into(), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("interrupted-alert").is_some());

        click(cx, "dismiss-interrupted");
        assert!(cx.debug_bounds("interrupted-alert").is_none());
    }

    /// As if the project had just been saved.
    fn mark_saved(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) {
        view.update(cx, |this, _| this.project.mark_saved());
    }

    fn showing(cx: &mut VisualTestContext, prompt: &str) -> bool {
        let selector: &'static str = Box::leak(format!("prompt: {prompt}").into_boxed_str());
        cx.debug_bounds(selector).is_some()
    }

    const STOP_AND_CLOSE: &str = "Stop burning and close?";
    const SAVE_UNTITLED: &str = "Save changes to Untitled?";

    /// Lets the burn's thread run until the window has closed.
    fn wait_for_close(cx: &mut VisualTestContext) {
        for _ in 0..1_000 {
            if cx.windows().is_empty() {
                return;
            }
            cx.executor().advance_clock(crate::burn_dialog::FRAME);
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the window stayed open");
    }

    #[gpui::test]
    fn closing_in_setup_or_after_the_burn_doesnt_ask_about_the_disc(cx: &mut TestAppContext) {
        let (view, cx, _burnable) = open(cx, "close-setup", 1);
        cx.simulate_keystrokes("ctrl-o");
        mark_saved(&view, cx);
        click(cx, "burn");
        assert!(cx.simulate_close(), "setup closes at once");

        click(cx, "burn-start");
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
        assert!(cx.simulate_close(), "Done closes at once");
        assert!(!cx.update(|window, _| window.has_active_prompt()));
    }

    #[gpui::test]
    fn closing_while_converting_cancels_without_asking_then_asks_to_save(cx: &mut TestAppContext) {
        let (observer, release) = hold_at(|e| matches!(e, BurnEvent::Converting { .. }));
        let drive = FakeDrive::new("E:", "Fake Writer").with_step(2_000);
        let (view, cx, burnable) =
            open_with(cx, "close-converting", 2, vec![drive], Some(observer));
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");

        assert!(!cx.simulate_close());
        cx.run_until_parked();

        assert!(!showing(cx, STOP_AND_CLOSE), "no burn confirm");
        assert_eq!(phase(&view, cx), Some(Phase::Setup), "cancelled");
        assert!(showing(cx, SAVE_UNTITLED));
        release.send(()).ok();
        answer(cx, "Don't save");
        assert!(cx.windows().is_empty());
        assert!(
            burnable.drive.written().is_none(),
            "the disc wasn't touched"
        );
    }

    #[gpui::test]
    fn closing_while_writing_asks_and_keep_burning_carries_on(cx: &mut TestAppContext) {
        let (view, cx, _burnable, release) = writing(cx, "close-keep");
        mark_saved(&view, cx);

        assert!(!cx.simulate_close());
        cx.run_until_parked();
        assert!(showing(cx, STOP_AND_CLOSE));
        answer(cx, "Keep burning");

        assert!(matches!(phase(&view, cx), Some(Phase::Writing { .. })));
        release.send(()).ok();
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
        assert_eq!(cx.windows().len(), 1, "still open");
    }

    #[gpui::test]
    fn stop_and_close_waits_for_the_drive_then_closes(cx: &mut TestAppContext) {
        let (view, cx, _burnable, release) = writing(cx, "close-stop");
        mark_saved(&view, cx);

        assert!(!cx.simulate_close());
        cx.run_until_parked();
        answer(cx, "Stop and close");

        assert!(matches!(phase(&view, cx), Some(Phase::Stopping { .. })));
        assert!(!cx.simulate_close(), "further closes do nothing");
        assert!(!cx.update(|window, _| window.has_active_prompt()));
        assert_eq!(cx.windows().len(), 1, "not until the drive stops");

        release.send(()).ok();
        wait_for_close(cx);
    }

    #[gpui::test]
    fn unsaved_the_drive_stops_before_the_save_prompt_and_cancel_stays_on_failed(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, _burnable, release) = writing(cx, "close-unsaved");

        assert!(!cx.simulate_close());
        cx.run_until_parked();
        assert!(showing(cx, STOP_AND_CLOSE), "the burn confirm comes first");
        answer(cx, "Stop and close");
        assert!(!showing(cx, SAVE_UNTITLED), "not while the drive stops");

        release.send(()).ok();
        let result = wait_for_result(&view, cx);
        cx.run_until_parked();
        assert!(matches!(&result, Phase::Failed(f) if f.is_cancelled()));
        assert!(showing(cx, SAVE_UNTITLED));

        answer(cx, "Cancel");
        assert_eq!(cx.windows().len(), 1);
        assert_eq!(phase(&view, cx), Some(result));
        assert!(cx.debug_bounds("burn-failed").is_some());
    }

    /// An observer that records every event the burn sends.
    fn recorder() -> (Observer, Arc<std::sync::Mutex<Vec<BurnEvent>>>) {
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = events.clone();
        let observer: Observer = Arc::new(move |event: &BurnEvent| {
            log.lock().unwrap().push(event.clone());
        });
        (observer, events)
    }

    fn failed(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> burnarr_burn::Failed {
        match wait_for_result(view, cx) {
            Phase::Failed(failed) => failed,
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[gpui::test]
    fn a_failed_burn_shows_its_kind_and_try_again_goes_back_to_setup(cx: &mut TestAppContext) {
        let (observer, events) = recorder();
        let drives = vec![
            FakeDrive::new("E:", "Empty now").failing_before_writing(DriveError::NoDisc),
            FakeDrive::new("F:", "Ready").with_step(2_000),
        ];
        let (view, cx, _burnable) = open_with(cx, "try-again", 2, drives.clone(), Some(observer));
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");

        let failed = failed(&view, cx);
        assert_eq!(failed.title(), "Burn stopped · the disc wasn't touched");
        assert_eq!(
            failed.body(),
            "There's no disc in drive E:. Insert a blank CD-R and try again."
        );
        assert!(cx.debug_bounds("burn-failed").is_some());
        assert!(cx.debug_bounds("burn-back").is_some());
        let cache = dialog(&view, cx, |d| d.cache_dir()).expect("a cache");

        click(cx, "burn-try-again");
        cx.run_until_parked();

        assert_eq!(phase(&view, cx), Some(Phase::Setup));
        assert!(cache.exists(), "the cache stays for the next try");
        // Another drive this time; the burn starts at Preparing.
        click(cx, "burn-drive-1");
        cx.run_until_parked();
        let converted = events.lock().unwrap().len();
        click(cx, "burn-start");
        assert!(matches!(wait_for_result(&view, cx), Phase::Done(_)));
        let again = events.lock().unwrap()[converted..].to_vec();
        assert_eq!(again.first(), Some(&BurnEvent::Preparing));
        assert!(
            !again
                .iter()
                .any(|e| matches!(e, BurnEvent::Converting { .. })),
            "nothing converted again"
        );
        let written = drives[1].written().expect("F: wrote");
        assert!(written.files.iter().all(|f| f.starts_with(&cache)));
    }

    #[gpui::test]
    fn a_ruined_disc_names_where_the_write_failed(cx: &mut TestAppContext) {
        let drive = FakeDrive::new("E:", "Fake Writer")
            .with_step(100)
            .failing_at(-5_000, DriveError::WriteError);
        let (view, cx, _burnable) = open_with(cx, "ruined", 1, vec![drive], None);
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");

        let failed = failed(&view, cx);
        assert_eq!(
            failed.title(),
            "Burn failed while writing the lead-in · this CD-R can't be used"
        );
        assert!(cx.debug_bounds("burn-try-again").is_some());
    }

    #[gpui::test]
    fn a_track_that_fails_to_convert_offers_only_back_and_becomes_an_error_row(
        cx: &mut TestAppContext,
    ) {
        let (view, cx, burnable) = open(cx, "convert-fails", 2);
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        std::fs::remove_file(burnable.dir.0.join("02.wav")).unwrap();
        click(cx, "burn");
        click(cx, "burn-start");

        let failed = failed(&view, cx);
        assert_eq!(
            failed.body(),
            "Couldn't read track 2, 02.wav: the file is missing. \
             Find it or remove the track, then burn again."
        );
        assert!(cx.debug_bounds("burn-try-again").is_none(), "no Try again");
        click(cx, "burn-back");
        cx.run_until_parked();

        assert_eq!(phase(&view, cx), None);
        let state = view.read_with(cx, |this, _| {
            this.project().tracks()[1].read_state().clone()
        });
        assert_eq!(state, ReadState::Error(ReadError::Missing));
        assert!(cx.debug_bounds("track-problem-1").is_some(), "an error row");
    }
    fn desktop(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> Effects {
        view.read_with(cx, |this, _| this.desktop().effects())
    }

    #[gpui::test]
    fn the_desktop_follows_the_burn_from_converting_to_the_result(cx: &mut TestAppContext) {
        let (observer, release) = hold_at(|e| matches!(e, BurnEvent::Writing { .. }));
        let (view, cx, _burnable) = open_with(
            cx,
            "desktop",
            2,
            vec![FakeDrive::new("E:", "Fake Writer").with_step(2_000)],
            Some(observer),
        );
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        assert_eq!(desktop(&view, cx), Activity::Idle.effects());

        click(cx, "burn-start");
        let converting = desktop(&view, cx);
        assert!(converting.keeps_awake && !converting.blocks_shutdown);
        assert_eq!(converting.taskbar, Taskbar::Indeterminate);

        let Phase::Writing { fraction, .. } =
            wait_for(&view, cx, |p| matches!(p, Phase::Writing { .. }))
        else {
            unreachable!()
        };
        let writing = desktop(&view, cx);
        assert!(writing.keeps_awake && writing.blocks_shutdown);
        assert_eq!(writing.taskbar, Taskbar::Progress(fraction));

        release.send(()).ok();
        wait_for_result(&view, cx);
        assert_eq!(desktop(&view, cx), Activity::Done.effects());

        click(cx, "burn-back");
        assert_eq!(desktop(&view, cx), Activity::Idle.effects());
    }

    #[gpui::test]
    fn a_session_that_ends_mid_write_cancels_the_burn(cx: &mut TestAppContext) {
        let (observer, release) = hold_at(|e| matches!(e, BurnEvent::Writing { .. }));
        let (view, cx, _burnable) = open_with(
            cx,
            "session-end",
            2,
            vec![FakeDrive::new("E:", "Fake Writer").with_step(100)],
            Some(observer),
        );
        cx.simulate_keystrokes("ctrl-o");
        click(cx, "burn");
        click(cx, "burn-start");
        wait_for(&view, cx, |p| matches!(p, Phase::Writing { .. }));
        assert!(!view.read_with(cx, |this, _| this.desktop().query_end_session()));

        view.read_with(cx, |this, _| this.desktop().end_session(true));
        release.send(()).ok();

        let Phase::Failed(failed) = wait_for_result(&view, cx) else {
            panic!("the burn failed");
        };
        assert!(failed.is_cancelled());
    }
}
