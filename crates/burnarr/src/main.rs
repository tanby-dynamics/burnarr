// No console window behind the app in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod burn_dialog;
mod edit_dialog;
mod installer_commands;
mod main_window;
mod project_io;
mod properties_dialog;
mod settings;
mod settings_dialog;
mod settings_io;
mod skipped;
mod track_details_dialog;
mod track_io;

// The build script's icon and notice generators, compiled again here so
// `cargo test` covers them.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../build/app_icon.rs"]
mod app_icon;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../build/notices.rs"]
mod notices;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../build/version_info.rs"]
mod version_info;

use std::path::PathBuf;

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
    // The installer runs the exe to read and write the Updates checkbox's
    // choice; those runs open no window.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if let Some(code) = installer_commands::run(&args, &settings_io::settings_io()) {
        std::process::exit(code);
    }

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
                    title: Some("Burnarr".into()),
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
            // Caches earlier runs left behind go, except those another
            // running burnarr is burning from; one cut off mid-write is
            // reported once.
            let swept = cx.background_spawn(async {
                burnarr_burn::sweep_stale_cache(&burnarr_burn::default_cache_root())
            });
            // `burnarr.exe some.burn` opens that project.
            let project_file = std::env::args_os().nth(1).map(PathBuf::from);
            cx.spawn(async move |cx| match opened.await {
                Ok(handle) => {
                    if let Some(file) = project_file {
                        handle
                            .update(cx, |view, window, cx| view.open_file(file, window, cx))
                            .ok();
                    }
                    handle
                        .update(cx, |view, window, cx| {
                            view.check_for_updates_at_startup(window, cx)
                        })
                        .ok();
                    if let Some(letter) = swept.await.interrupted {
                        handle
                            .update(cx, |view, _, cx| {
                                view.report_interrupted_burn(letter.into(), cx)
                            })
                            .ok();
                    }
                }
                Err(error) => {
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
