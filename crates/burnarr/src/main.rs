// No console window behind the app in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod main_window;
mod skipped;
mod track_io;

use burnarr_ui::Assets;
use gpui::{
    App, Bounds, Focusable, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use main_window::MainWindow;

/// Default and minimum window sizes, from "The window" in
/// `docs/design/patterns.md`.
const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
const MIN_SIZE: (f32, f32) = (960., 640.);

fn main() {
    gpui_platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            if let Err(error) = burnarr_ui::init(cx) {
                eprintln!("burnarr: could not load the design system: {error:#}");
                cx.quit();
                return;
            }
            main_window::bind_keys(cx);

            let bounds = Bounds::centered(None, size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
                titlebar: Some(TitlebarOptions {
                    title: Some("burnarr".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                app_id: Some("burnarr".into()),
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| {
                    // Swap the maximise and restore icons as the window changes.
                    cx.observe_window_bounds(window, |_, _, cx| cx.notify())
                        .detach();
                    MainWindow::new(track_io::track_io(), window, cx)
                });
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                view
            });
            cx.spawn(async move |cx| {
                if let Err(error) = opened.await {
                    eprintln!("burnarr: could not open the main window: {error:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
