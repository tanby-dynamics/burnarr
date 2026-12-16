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

    use burnarr_burn::{FakeDrive, FakeDrives};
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
        let drive = FakeDrive::new("E:", "Fake Writer").with_step(2_000);
        let setup = BurnSetup {
            drives: Arc::new(FakeDrives(vec![drive.clone()])),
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
