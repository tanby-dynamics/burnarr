//! Telling the user about an Update: the quiet check when Burnarr starts,
//! and Check now in Settings. Burnarr never downloads or installs anything
//! itself (ADR 0003).

use std::sync::Arc;

use burnarr_update::{
    Check, CheckError, FakeReleaseSource, GitHubReleases, Outcome, Release, ReleaseSource, Version,
};
use gpui::{Context, Entity, PromptButton, PromptLevel, Task, Window, prelude::*};

use crate::settings_dialog::SettingsDialog;

use super::MainWindow;

/// How this run of Burnarr checks for Updates.
#[derive(Clone)]
pub struct UpdateChecks {
    source: Arc<dyn ReleaseSource>,
    running: Version,
    /// Whether to check when Burnarr starts, if Settings allow it.
    at_startup: bool,
}

impl UpdateChecks {
    /// Release builds ask GitHub, at startup too. Debug builds ask GitHub
    /// only on Check now, unless run with `BURNARR_FAKE_UPDATE=<version>`,
    /// which fakes a Release with that version and checks at startup.
    pub fn system() -> Self {
        let running = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo versions are SemVer");
        if cfg!(debug_assertions)
            && let Ok(fake) = std::env::var("BURNARR_FAKE_UPDATE")
        {
            if Version::parse(&fake).is_ok() {
                return Self {
                    source: Arc::new(FakeReleaseSource::release(&fake)),
                    running,
                    at_startup: true,
                };
            }
            eprintln!("burnarr: BURNARR_FAKE_UPDATE={fake} isn't a version; ignoring it");
        }
        Self {
            source: Arc::new(GitHubReleases::new(&running)),
            running,
            at_startup: !cfg!(debug_assertions),
        }
    }
}

/// The Update prompt's title and detail: "Burnarr 0.3.0 is available.
/// You have 0.2.0."
fn available(release: &Release, running: &Version) -> (String, String) {
    (
        format!("Burnarr {} is available", release.version),
        format!("You have {running}."),
    )
}

impl MainWindow {
    /// Checks against `source` as if `running` were the running version.
    #[cfg(test)]
    pub fn with_updates(mut self, source: impl ReleaseSource + 'static, running: &str) -> Self {
        self.updates = UpdateChecks {
            source: Arc::new(source),
            running: Version::parse(running).expect("a version"),
            at_startup: true,
        };
        self
    }

    /// Asks the Release source off the UI thread.
    fn run_check(
        &self,
        kind: Check,
        skipped: Option<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Outcome, CheckError>> {
        let source = self.updates.source.clone();
        let running = self.updates.running.clone();
        cx.background_spawn(async move {
            burnarr_update::check(&*source, &running, skipped.as_deref(), kind)
        })
    }

    /// Checks for an Update in the background, once the window is open,
    /// when Settings allow it. An Update found is shown once no modal is
    /// open; a failure only goes to stderr.
    pub fn check_for_updates_at_startup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.updates.at_startup || !self.settings().check_for_updates {
            return;
        }
        let skipped = self.settings().skipped_version.clone();
        let check = self.run_check(Check::Startup, skipped, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = check.await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(Outcome::Update(release)) => {
                    this.pending_update = Some(release);
                    this.show_pending_update(window, cx);
                }
                Ok(Outcome::UpToDate) => {}
                Err(error) => eprintln!("burnarr: couldn't check for updates: {error}"),
            })
            .ok();
        })
        .detach();
    }

    /// Shows the Update found at startup, unless a modal is open; then it
    /// waits, and the next render tries again.
    pub(super) fn show_pending_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open(window) {
            return;
        }
        let Some(release) = self.pending_update.take() else {
            return;
        };
        let (title, detail) = available(&release, &self.updates.running);
        let answer = window.prompt(
            PromptLevel::Info,
            &title,
            Some(&detail),
            &[
                PromptButton::new(SKIP),
                PromptButton::cancel("Not now"),
                PromptButton::ok(DOWNLOAD),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| match answer {
                0 => {
                    let mut settings = this.settings().clone();
                    settings.skipped_version = Some(release.version.to_string());
                    this.save_settings_or_say(settings, "OK", window, cx);
                }
                2 => cx.open_url(&release.url),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    /// Check now: checks by hand, ignoring the Skipped version, while the
    /// Settings dialog says it's checking, then reports what it found.
    pub(super) fn check_now(
        &mut self,
        dialog: Entity<SettingsDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        dialog.update(cx, |dialog, cx| dialog.set_checking(true, cx));
        let dialog = dialog.downgrade();
        let check = self.run_check(Check::Manual, None, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = check.await;
            dialog
                .update(cx, |dialog, cx| dialog.set_checking(false, cx))
                .ok();
            this.update_in(cx, |this, window, cx| {
                this.report_check(outcome, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Says what Check now found.
    fn report_check(
        &mut self,
        outcome: Result<Outcome, CheckError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Ok(Outcome::Update(release)) => {
                let (title, detail) = available(&release, &self.updates.running);
                let answer = window.prompt(
                    PromptLevel::Info,
                    &title,
                    Some(&detail),
                    &[PromptButton::cancel("Close"), PromptButton::ok(DOWNLOAD)],
                    cx,
                );
                cx.spawn(async move |_, cx| {
                    if answer.await == Ok(1) {
                        cx.update(|cx| cx.open_url(&release.url));
                    }
                })
                .detach();
            }
            Ok(Outcome::UpToDate) => {
                let title = format!("Burnarr {} is the latest version", self.updates.running);
                drop(window.prompt(PromptLevel::Info, &title, None, &["OK"], cx));
            }
            Err(error) => {
                drop(window.prompt(
                    PromptLevel::Warning,
                    "Couldn't check for updates",
                    Some(&error.to_string()),
                    &["OK"],
                    cx,
                ));
            }
        }
    }
}

const DOWNLOAD: &str = "Download";
const SKIP: &str = "Skip this version";

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use burnarr_update::FakeReleaseSource;
    use gpui::{Entity, Modifiers, PromptLevel, Task, TestAppContext, VisualTestContext};

    use super::super::{MainWindow, TrackIo};
    use crate::settings::fake::FakeSettingsFile;

    const PAGE: &str = "https://github.com/tanby-dynamics/burnarr/releases/tag/v0.3.0";

    /// Opens the window on `file`, running 0.2.0 against `source`.
    fn open_window<'a>(
        cx: &'a mut TestAppContext,
        file: &FakeSettingsFile,
        source: FakeReleaseSource,
    ) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            super::super::bind_keys(cx);
            burnarr_ui::bind_modal_keys(cx);
            burnarr_ui::bind_menu_keys(cx);
            burnarr_ui::install_prompts(cx);
        });
        let io = TrackIo {
            pick_tracks: Rc::new(|_, _| Task::ready(None)),
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: Rc::new(|_, cx| cx.background_executor().spawn(std::future::pending())),
        };
        let settings_io = file.io();
        let (view, cx) = cx.add_window_view(|window, cx| {
            MainWindow::new(io, window, cx)
                .with_settings_io(settings_io)
                .with_updates(source, "0.2.0")
        });
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
        cx.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn start(view: &Entity<MainWindow>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| this.check_for_updates_at_startup(window, cx))
        });
        cx.run_until_parked();
    }

    fn leak(name: String) -> &'static str {
        Box::leak(name.into_boxed_str())
    }

    fn shown(cx: &mut VisualTestContext, selector: &str) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(leak(selector.to_owned())).is_some()
    }

    fn prompting(cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.update(|window, _| window.has_active_prompt())
    }

    fn click(cx: &mut VisualTestContext, selector: &str) {
        let bounds = cx
            .debug_bounds(leak(selector.to_owned()))
            .unwrap_or_else(|| panic!("no {selector}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn saved(file: &FakeSettingsFile) -> Option<serde_json::Value> {
        file.text
            .borrow()
            .as_deref()
            .map(|text| serde_json::from_str(text).unwrap())
    }

    #[gpui::test]
    fn startup_shows_an_update(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        assert!(!prompting(cx), "nothing until the check");
        start(&view, cx);
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
        assert!(shown(cx, "prompt-detail: You have 0.2.0."));
        assert!(shown(cx, "prompt-Download"));
        assert!(shown(cx, "prompt-Skip this version"));
        assert!(shown(cx, "prompt-Not now"));
    }

    #[gpui::test]
    fn download_opens_the_release_page(cx: &mut TestAppContext) {
        let (view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::release("0.3.0"),
        );
        start(&view, cx);
        click(cx, "prompt-Download");
        assert!(!prompting(cx));
        assert_eq!(cx.opened_url().as_deref(), Some(PAGE));
    }

    #[gpui::test]
    fn not_now_closes_and_remembers_nothing(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        click(cx, "prompt-Not now");
        assert!(!prompting(cx));
        assert_eq!(cx.opened_url(), None);
        assert_eq!(saved(&file), None);
    }

    #[gpui::test]
    fn skip_saves_the_skipped_version(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "theme": "night" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        click(cx, "prompt-Skip this version");
        assert!(!prompting(cx));
        assert_eq!(
            saved(&file),
            Some(serde_json::json!({
                "check_for_updates": true,
                "skipped_version": "0.3.0",
                "theme": "night",
            }))
        );
        let skipped = view.read_with(cx, |this, _| this.settings().skipped_version.clone());
        assert_eq!(skipped.as_deref(), Some("0.3.0"));

        // The next start stays quiet about it.
        start(&view, cx);
        assert!(!prompting(cx));
    }

    #[gpui::test]
    fn a_failed_skip_says_so(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        file.read_only.set(true);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        click(cx, "prompt-Skip this version");
        assert!(shown(cx, "prompt: Couldn't save Settings"));
        click(cx, "prompt-OK");
        assert!(!prompting(cx));
        assert_eq!(saved(&file), None);
    }

    #[gpui::test]
    fn startup_stays_quiet_about_the_skipped_version(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        assert!(!prompting(cx));
    }

    #[gpui::test]
    fn startup_reports_a_release_newer_than_the_skipped_version(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.4.0"));
        start(&view, cx);
        assert!(shown(cx, "prompt: Burnarr 0.4.0 is available"));
    }

    #[gpui::test]
    fn startup_stays_quiet_when_up_to_date_or_failing(cx: &mut TestAppContext) {
        for source in [
            FakeReleaseSource::release("0.2.0"),
            FakeReleaseSource::none(),
            FakeReleaseSource::failing("Burnarr couldn't reach GitHub."),
        ] {
            let (view, cx) = open_window(cx, &FakeSettingsFile::missing(), source);
            start(&view, cx);
            assert!(!prompting(cx));
        }
    }

    #[gpui::test]
    fn no_check_when_checking_is_off(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "check_for_updates": false }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        assert!(!prompting(cx));
    }

    #[gpui::test]
    fn an_update_waits_until_no_modal_is_open(cx: &mut TestAppContext) {
        let (view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::release("0.3.0"),
        );
        cx.simulate_keystrokes("ctrl-,");
        assert!(shown(cx, "settings-dialog"));
        start(&view, cx);
        assert!(!prompting(cx), "Settings isn't interrupted");

        click(cx, "settings-cancel");
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
    }

    #[gpui::test]
    fn an_update_waits_behind_a_prompt_and_about(cx: &mut TestAppContext) {
        let (view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::release("0.3.0"),
        );
        cx.update(|window, cx| {
            drop(window.prompt(PromptLevel::Info, "Hello", None, &["OK"], cx));
        });
        start(&view, cx);
        assert!(shown(cx, "prompt: Hello"));
        click(cx, "prompt-OK");
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
        click(cx, "prompt-Not now");

        click(cx, "menu-Help");
        click(cx, "menu-item-About Burnarr…");
        assert!(shown(cx, "about-dialog"));
        start(&view, cx);
        assert!(!prompting(cx), "About isn't interrupted");
        click(cx, "about-close");
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
    }

    fn check_now(cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("ctrl-,");
        click(cx, "settings-check-now");
    }

    #[gpui::test]
    fn check_now_reports_the_skipped_version_with_download_and_close(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let (_view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        check_now(cx);
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
        assert!(shown(cx, "prompt-detail: You have 0.2.0."));
        assert!(!shown(cx, "prompt-Skip this version"));
        assert!(!shown(cx, "prompt-Not now"));
        click(cx, "prompt-Close");
        assert!(!prompting(cx));
        assert!(shown(cx, "settings-dialog"), "Settings stays open");

        click(cx, "settings-check-now");
        click(cx, "prompt-Download");
        assert_eq!(cx.opened_url().as_deref(), Some(PAGE));
        assert!(shown(cx, "settings-dialog"));
    }

    #[gpui::test]
    fn check_now_says_when_this_is_the_latest_version(cx: &mut TestAppContext) {
        for source in [
            FakeReleaseSource::release("0.2.0"),
            FakeReleaseSource::none(),
        ] {
            let (_view, cx) = open_window(cx, &FakeSettingsFile::missing(), source);
            check_now(cx);
            assert!(shown(cx, "prompt: Burnarr 0.2.0 is the latest version"));
            click(cx, "prompt-OK");
            assert!(!prompting(cx));
            assert!(shown(cx, "settings-dialog"));
        }
    }

    #[gpui::test]
    fn check_now_says_when_the_check_failed(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::failing("Burnarr couldn't reach GitHub."),
        );
        check_now(cx);
        assert!(shown(cx, "prompt: Couldn't check for updates"));
        assert!(shown(cx, "prompt-detail: Burnarr couldn't reach GitHub."));
        click(cx, "prompt-OK");
        assert!(shown(cx, "settings-dialog"));
    }
}
