// No console window behind the app in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use burnarr_ui::{Assets, WindowFrame};
use gpui::{
    App, Bounds, Context, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, prelude::*, px, size,
};

/// Default and minimum window sizes, from "The window" in
/// `docs/design/patterns.md`.
const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
const MIN_SIZE: (f32, f32) = (960., 640.);

struct MainWindow;

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        WindowFrame::new()
    }
}

fn main() {
    gpui_platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            if let Err(error) = burnarr_ui::init(cx) {
                eprintln!("burnarr: could not load the design system: {error:#}");
                cx.quit();
                return;
            }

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
                cx.new(|cx| {
                    // Swap the maximise and restore icons as the window changes.
                    cx.observe_window_bounds(window, |_, _, cx| cx.notify())
                        .detach();
                    MainWindow
                })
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
