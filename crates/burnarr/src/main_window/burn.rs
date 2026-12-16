//! The Burn dialog over the main window, opened by the Burn button and the
//! `Burn` action (Disc › Burn…, Ctrl+B; see `menus.rs`). While the dialog
//! is open the project can't change: the dialog sits beside the window's
//! content rather than inside it, so the main window's shortcuts don't
//! reach it, the menus are inert, and drops are ignored.

use std::path::PathBuf;
use std::sync::Arc;

use burnarr_burn::{BurnSnapshot, DriveList, default_cache_root};
use gpui::{Context, Window, prelude::*};

use super::MainWindow;
use crate::burn_dialog::{BurnDialog, BurnDialogEvent};

/// Where burns go and where they cache their audio: swapped in tests.
#[derive(Clone)]
pub struct BurnSetup {
    pub drives: Arc<dyn DriveList>,
    pub cache_root: PathBuf,
}

impl BurnSetup {
    /// The app's drives (see [`burnarr_burn::drives`]) and `%TEMP%\burnarr`.
    pub fn system() -> Self {
        Self {
            drives: burnarr_burn::drives(),
            cache_root: default_cache_root(),
        }
    }
}

impl MainWindow {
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

    /// Burn and Ctrl+B: opens the Burn dialog on a snapshot of the
    /// project, unless Burn is off.
    pub(super) fn open_burn_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_locked() {
            return;
        }
        let Ok(snapshot) = BurnSnapshot::new(&self.project) else {
            return;
        };
        let name = self.name();
        let setup = self.burn_setup.clone();
        let dialog = cx.new(|cx| BurnDialog::new(name, snapshot, setup, cx));
        cx.subscribe_in(&dialog, window, |this, _, event, window, cx| match event {
            BurnDialogEvent::Closed => {
                // Dropping the dialog drops its burn, which deletes the cache.
                this.burn_dialog = None;
                window.focus(&this.focus, cx);
                cx.notify();
            }
        })
        .detach();
        let focus = dialog.read(cx).focus_handle();
        window.focus(&focus, cx);
        self.burn_dialog = Some(dialog);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::Duration;

    use burnarr_burn::{Badge, BusyReason, DiscStatus, FakeDrive, FakeDrives, Footer, WriteSpeed};
    use burnarr_project::{GapMode, Length, ReadState, TrackInfo};
    use gpui::{
        ExternalPaths, FileDropEvent, Modifiers, MouseButton, Task, TestAppContext,
        VisualTestContext, px,
    };

    use super::super::{PickTracks, TrackIo};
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
        open_with(cx, name, tracks, vec![drive])
    }

    /// [`open`], burning to `drives` (the first is `Burnable::drive`, or an
    /// unused fake when there are none).
    fn open_with<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
        tracks: usize,
        drives: Vec<FakeDrive>,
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
        };
        cx.update(|cx| {
            super::super::bind_keys(cx);
            burnarr_ui::bind_modal_keys(cx);
            burnarr_ui::bind_menu_keys(cx);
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
        for _ in 0..1_000 {
            cx.executor().advance_clock(crate::burn_dialog::FRAME);
            cx.run_until_parked();
            match phase(view, cx) {
                Some(phase @ (Phase::Done(_) | Phase::Failed(_))) => return phase,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("the burn didn't finish: {:?}", phase(view, cx));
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
        let (view, cx, _burnable) = open_with(cx, "badges", 1, drives);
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
        let (view, cx, _burnable) = open_with(cx, "no-drives", 1, vec![]);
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
        let (view, cx, _burnable) = open_with(cx, "ready", 2, drives);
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
        let (view, cx, burnable) = open_with(cx, "misfit", 2, drives);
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
        let (view, cx, burnable) = open_with(cx, "poll", 1, drives);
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
        // Clicks on the window below the dialog.
        let two_seconds = cx.debug_bounds("gap-two-seconds");
        if let Some(bounds) = two_seconds {
            cx.simulate_click(bounds.center(), Modifiers::none());
        }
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
}
