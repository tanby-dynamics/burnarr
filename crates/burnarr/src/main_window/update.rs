//! Telling the user about an Update: the quiet check when Burnarr starts,
//! Check now in Settings, and the title bar's version. Burnarr never downloads or installs anything
//! itself (ADR 0003).

use std::sync::Arc;

use burnarr_ui::TitleBarVersion;
use burnarr_update::{
    Check, CheckError, FakeReleaseSource, GitHubReleases, Outcome, Release, ReleaseSource, Version,
};
use gpui::{ClickEvent, Context, Entity, PromptButton, PromptLevel, Task, Window, prelude::*};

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

    /// The running version for the title bar and, when Settings allow
    /// checking and a check has worked, whether there's an Update, linked to
    /// its page. The Skipped version is still an Update here.
    pub(super) fn title_bar_version(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> TitleBarVersion {
        let version = TitleBarVersion::new(self.updates.running.to_string());
        if !self.settings().check_for_updates {
            return version;
        }
        match &self.last_check {
            None => version,
            Some(Outcome::UpToDate) => version.note("latest"),
            Some(Outcome::Update(release) | Outcome::Skipped(release)) => {
                let url = release.url.clone();
                version
                    .link(
                        "update available",
                        cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)),
                    )
                    .inert(self.modal_open(window))
            }
        }
    }

    /// Keeps what a check found for the title bar. A failed check leaves
    /// what the last one found.
    fn remember_check(&mut self, outcome: &Result<Outcome, CheckError>, cx: &mut Context<Self>) {
        if let Ok(outcome) = outcome {
            self.last_check = Some(outcome.clone());
            cx.notify();
        }
    }

    /// Asks the Release source off the UI thread.
    fn run_check(
        &self,
        kind: Check,
        skipped: Option<Version>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Outcome, CheckError>> {
        let source = self.updates.source.clone();
        let running = self.updates.running.clone();
        cx.background_spawn(async move {
            burnarr_update::check(&*source, &running, skipped.as_ref(), kind)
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
            this.update_in(cx, |this, window, cx| {
                this.remember_check(&outcome, cx);
                match outcome {
                    Ok(Outcome::Update(release)) => {
                        this.pending_update = Some(release);
                        this.show_pending_update(window, cx);
                    }
                    Ok(Outcome::Skipped(_) | Outcome::UpToDate) => {}
                    Err(error) => eprintln!("burnarr: couldn't check for updates: {error}"),
                }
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
        let answer = ask_about(
            &release,
            &self.updates.running,
            Answer::AT_STARTUP,
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(answer) = answer.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| match answer {
                Answer::Skip => {
                    let mut settings = this.settings().clone();
                    settings.skipped_version = Some(release.version.clone());
                    this.save_settings_or_say(settings, CLOSE, window, cx);
                }
                Answer::Download => cx.open_url(&release.url),
                Answer::Later | Answer::Close => {}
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
        self.remember_check(&outcome, cx);
        match outcome {
            Ok(Outcome::Update(release) | Outcome::Skipped(release)) => {
                let answer =
                    ask_about(&release, &self.updates.running, Answer::BY_HAND, window, cx);
                cx.spawn(async move |_, cx| {
                    if answer.await == Some(Answer::Download) {
                        cx.update(|cx| cx.open_url(&release.url));
                    }
                })
                .detach();
            }
            Ok(Outcome::UpToDate) => {
                let title = format!("Burnarr {} is the latest version", self.updates.running);
                drop(window.prompt(PromptLevel::Info, &title, None, &[CLOSE], cx));
            }
            Err(error) => {
                eprintln!("burnarr: couldn't check for updates: {error}");
                drop(window.prompt(
                    PromptLevel::Warning,
                    "Couldn't check for updates",
                    Some(error.message()),
                    &[CLOSE],
                    cx,
                ));
            }
        }
    }
}

/// The answers to the Update prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// Saves the Skipped version.
    Skip,
    /// Closes the prompt; the next start asks again.
    Later,
    /// Closes the prompt (Check now's, where there's nothing to skip).
    Close,
    /// Opens the Release's page.
    Download,
}

impl Answer {
    /// The startup prompt's buttons, in order.
    const AT_STARTUP: &[Self] = &[Self::Skip, Self::Later, Self::Download];
    /// Check now's buttons, in order.
    const BY_HAND: &[Self] = &[Self::Close, Self::Download];

    fn button(self) -> PromptButton {
        match self {
            Self::Skip => PromptButton::new("Skip this version"),
            Self::Later => PromptButton::cancel("Remind me later"),
            Self::Close => PromptButton::cancel(CLOSE),
            Self::Download => PromptButton::ok("Download"),
        }
    }
}

/// Shows the Update prompt for `release` with `answers` as its buttons,
/// resolving to the one chosen.
fn ask_about(
    release: &Release,
    running: &Version,
    answers: &'static [Answer],
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> impl Future<Output = Option<Answer>> + use<> {
    let (title, detail) = available(release, running);
    let buttons: Vec<PromptButton> = answers.iter().map(|answer| answer.button()).collect();
    let chosen = window.prompt(PromptLevel::Info, &title, Some(&detail), &buttons, cx);
    async move { answers.get(chosen.await.ok()?).copied() }
}

/// The button that only closes a prompt.
const CLOSE: &str = "Close";
#[cfg(test)]
mod tests {
    use burnarr_update::{CheckError, FakeReleaseSource, Release, ReleaseSource, Version};
    use gpui::{Entity, PromptLevel, TestAppContext, VisualTestContext};

    use super::super::MainWindow;
    use super::super::test_support::{click, prompting, shown};
    use crate::settings::fake::FakeSettingsFile;

    const PAGE: &str = "https://github.com/tanby-dynamics/burnarr/releases/tag/v0.3.0";

    /// Opens the window on `file`, running 0.2.0 against `source`.
    fn open_window<'a>(
        cx: &'a mut TestAppContext,
        file: &FakeSettingsFile,
        source: impl ReleaseSource + 'static,
    ) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
        let io = file.io();
        super::super::test_support::open_window(cx, |window| {
            window.with_settings_io(io).with_updates(source, "0.2.0")
        })
    }

    fn start(view: &Entity<MainWindow>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| this.check_for_updates_at_startup(window, cx))
        });
        cx.run_until_parked();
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
        assert!(shown(cx, "prompt-Remind me later"));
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
    fn remind_me_later_closes_and_remembers_nothing(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::missing();
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        click(cx, "prompt-Remind me later");
        assert!(!prompting(cx));
        assert_eq!(cx.opened_url(), None);
        assert_eq!(file.saved(), None);
    }

    #[gpui::test]
    fn skip_saves_the_skipped_version(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "theme": "night" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        click(cx, "prompt-Skip this version");
        assert!(!prompting(cx));
        assert_eq!(
            file.saved(),
            Some(serde_json::json!({
                "check_for_updates": true,
                "skipped_version": "0.3.0",
                "theme": "night",
            }))
        );
        let skipped = view.read_with(cx, |this, _| this.settings().skipped_version.clone());
        assert_eq!(skipped, Some(Version::new(0, 3, 0)));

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
        assert!(shown(cx, "prompt: Couldn't save settings"));
        click(cx, "prompt-Close");
        assert!(!prompting(cx));
        assert_eq!(file.saved(), None);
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
            drop(window.prompt(PromptLevel::Info, "Hello", None, &["Close"], cx));
        });
        start(&view, cx);
        assert!(shown(cx, "prompt: Hello"));
        click(cx, "prompt-Close");
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
        click(cx, "prompt-Remind me later");

        click(cx, "menu-Help");
        click(cx, "menu-item-About Burnarr…");
        assert!(shown(cx, "about-dialog"));
        start(&view, cx);
        assert!(!prompting(cx), "About isn't interrupted");
        click(cx, "about-close");
        assert!(shown(cx, "prompt: Burnarr 0.3.0 is available"));
    }

    const LATEST: &str = "title-bar-version-note: latest";
    const LINK: &str = "title-bar-version-link";

    #[gpui::test]
    fn the_title_bar_shows_only_the_version_until_a_check_works(cx: &mut TestAppContext) {
        let (view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::failing("Burnarr couldn't reach GitHub."),
        );
        assert!(shown(cx, "title-bar-version: 0.2.0"));
        assert!(!shown(cx, LATEST) && !shown(cx, LINK));
        start(&view, cx);
        assert!(shown(cx, "title-bar-version: 0.2.0"));
        assert!(!shown(cx, LATEST) && !shown(cx, LINK), "the check failed");
    }

    #[gpui::test]
    fn the_title_bar_says_latest_when_up_to_date(cx: &mut TestAppContext) {
        for source in [
            FakeReleaseSource::release("0.2.0"),
            FakeReleaseSource::none(),
        ] {
            let (view, cx) = open_window(cx, &FakeSettingsFile::missing(), source);
            start(&view, cx);
            assert!(shown(cx, LATEST));
            assert!(!shown(cx, LINK));
        }
    }

    #[gpui::test]
    fn the_title_bar_links_to_an_update_once_its_prompt_closes(cx: &mut TestAppContext) {
        let (view, cx) = open_window(
            cx,
            &FakeSettingsFile::missing(),
            FakeReleaseSource::release("0.3.0"),
        );
        start(&view, cx);
        assert!(prompting(cx));
        assert!(!shown(cx, LATEST));
        click(cx, LINK);
        assert_eq!(cx.opened_url(), None, "inert under the prompt");

        click(cx, "prompt-Remind me later");
        click(cx, LINK);
        assert_eq!(cx.opened_url().as_deref(), Some(PAGE));
    }

    #[gpui::test]
    fn the_title_bar_still_links_to_the_skipped_version(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        assert!(!prompting(cx));
        assert!(!shown(cx, LATEST));
        click(cx, LINK);
        assert_eq!(cx.opened_url().as_deref(), Some(PAGE));
    }

    #[gpui::test]
    fn the_title_bar_follows_check_now_only_while_checking_is_on(cx: &mut TestAppContext) {
        let file = FakeSettingsFile::with(r#"{ "check_for_updates": false }"#);
        let (_view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        check_now(cx);
        click(cx, "prompt-Close");
        assert!(shown(cx, "title-bar-version: 0.2.0"));
        assert!(!shown(cx, LINK), "checking is off");

        // Turning it on shows what Check now found; turning it off hides it.
        click(cx, "settings-check-for-updates");
        assert!(!shown(cx, LINK), "not saved yet");
        click(cx, "settings-save");
        assert!(shown(cx, LINK));
        cx.simulate_keystrokes("ctrl-,");
        click(cx, "settings-check-for-updates");
        click(cx, "settings-save");
        assert!(!shown(cx, LINK));
    }

    /// Answers the first check with 0.2.0, then fails.
    struct OnceThenUnreachable(std::sync::atomic::AtomicBool);

    impl ReleaseSource for OnceThenUnreachable {
        fn latest(&self) -> Result<Option<Release>, CheckError> {
            if self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return Unreachable.latest();
            }
            FakeReleaseSource::release("0.2.0").latest()
        }
    }

    #[gpui::test]
    fn a_failed_check_leaves_what_the_title_bar_says(cx: &mut TestAppContext) {
        let source = OnceThenUnreachable(false.into());
        let (view, cx) = open_window(cx, &FakeSettingsFile::missing(), source);
        start(&view, cx);
        assert!(shown(cx, LATEST));
        check_now(cx);
        assert!(shown(cx, "prompt: Couldn't check for updates"));
        assert!(shown(cx, LATEST));
    }

    #[gpui::test]
    fn the_title_bar_fits_the_version_and_a_long_name_at_the_smallest_size(
        cx: &mut TestAppContext,
    ) {
        let file = FakeSettingsFile::with(r#"{ "skipped_version": "0.3.0" }"#);
        let (view, cx) = open_window(cx, &file, FakeReleaseSource::release("0.3.0"));
        start(&view, cx);
        cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(640.)));
        let width = cx.debug_bounds(LINK).expect(LINK).size.width;
        view.update(cx, |this, cx| {
            this.file = Some(format!("D:/{}.burn", "long ".repeat(40)).into());
            cx.notify();
        });
        cx.run_until_parked();

        let mut bounds = |selector| cx.debug_bounds(selector).expect(selector);
        let (version, link) = (bounds("title-bar-version: 0.2.0"), bounds(LINK));
        let (name, menu) = (bounds("document-name"), bounds("menu-File"));
        assert_eq!(link.size.width, width, "the status never shortens");
        assert!(version.right() <= link.left());
        assert!(link.right() <= name.left());
        assert!(name.size.width > gpui::px(100.), "{name:?}");
        assert!(name.right() <= menu.left());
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
        assert!(!shown(cx, "prompt-Remind me later"));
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
            click(cx, "prompt-Close");
            assert!(!prompting(cx));
            assert!(shown(cx, "settings-dialog"));
        }
    }

    /// A check that fails with a raw cause behind its message.
    struct Unreachable;

    impl ReleaseSource for Unreachable {
        fn latest(&self) -> Result<Option<Release>, CheckError> {
            Err(CheckError::new("Burnarr couldn't reach GitHub.")
                .with_detail("io: Connection refused (os error 10061)"))
        }
    }

    #[gpui::test]
    fn check_now_says_when_the_check_failed_without_its_raw_cause(cx: &mut TestAppContext) {
        let (_view, cx) = open_window(cx, &FakeSettingsFile::missing(), Unreachable);
        check_now(cx);
        assert!(shown(cx, "prompt: Couldn't check for updates"));
        assert!(shown(cx, "prompt-detail: Burnarr couldn't reach GitHub."));
        click(cx, "prompt-Close");
        assert!(shown(cx, "settings-dialog"));
    }
}
