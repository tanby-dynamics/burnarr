//! What the main window's GPUI tests share: opening the window as the app
//! does, and finding and clicking what it draws by debug selector.

use std::rc::Rc;

use gpui::{Entity, Modifiers, Task, TestAppContext, VisualTestContext};

use super::{MainWindow, TrackIo};

/// A [`TrackIo`] whose dialogs pick nothing and whose reads never finish.
pub fn idle_track_io() -> TrackIo {
    TrackIo {
        pick_tracks: Rc::new(|_, _| Task::ready(None)),
        pick_folder: Rc::new(|_, _| Task::ready(None)),
        read_track: Rc::new(|_, cx| cx.background_executor().spawn(std::future::pending())),
    }
}

/// [`open_window_with`] on [`idle_track_io`].
pub fn open_window(
    cx: &mut TestAppContext,
    build: impl FnOnce(MainWindow) -> MainWindow,
) -> (Entity<MainWindow>, &mut VisualTestContext) {
    open_window_with(cx, idle_track_io(), build)
}

/// Opens the main window on `io`, the way the app sets up its keys and
/// prompts, at the default size and focused. `build` finishes the window,
/// for example with fake Settings.
pub fn open_window_with(
    cx: &mut TestAppContext,
    io: TrackIo,
    build: impl FnOnce(MainWindow) -> MainWindow,
) -> (Entity<MainWindow>, &mut VisualTestContext) {
    cx.update(|cx| {
        super::bind_keys(cx);
        burnarr_ui::bind_modal_keys(cx);
        burnarr_ui::bind_menu_keys(cx);
        burnarr_ui::bind_text_input_keys(cx);
        burnarr_ui::bind_scrubber_keys(cx);
        burnarr_ui::install_prompts(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| build(MainWindow::new(io, window, cx)));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    cx.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    (view, cx)
}

/// `debug_bounds` takes only static names.
pub fn leak(name: impl AsRef<str>) -> &'static str {
    Box::leak(name.as_ref().to_owned().into_boxed_str())
}

/// Whether something with the debug selector `selector` is drawn.
pub fn shown(cx: &mut VisualTestContext, selector: impl AsRef<str>) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(leak(selector)).is_some()
}

/// Clicks the middle of what `selector` names; panics if it isn't drawn.
pub fn click(cx: &mut VisualTestContext, selector: impl AsRef<str>) {
    let selector = selector.as_ref();
    let bounds = cx
        .debug_bounds(leak(selector))
        .unwrap_or_else(|| panic!("no {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Sets 2-second gaps the way the user does: in Project properties.
pub fn choose_two_second_gaps(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("ctrl-p");
    click(cx, "properties-gap-two-seconds");
    click(cx, "properties-apply");
}

/// Whether a prompt is open.
pub fn prompting(cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.update(|window, _| window.has_active_prompt())
}
