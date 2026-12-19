//! The Burn dialog: setup, then the burn's phases (Converting, Preparing,
//! Writing, Finishing), then Done or Failed, all in one modal over the main
//! window. It owns the burn, and so the burn's cache: closing the dialog
//! drops both.
//!
//! Cancel while converting stops the burn and goes back to setup. From
//! Preparing on, Cancel asks first (the disc will be ruined), then the
//! dialog waits in Stopping, with nothing to click, until the drive lets go
//! and the burn fails as cancelled.
//!
//! Failed shows one red alert, its title naming the kind and its body what
//! happened (the copy is `burnarr_burn::Failed`'s). Try again goes back to
//! setup keeping the burn, so the next Burn reuses its converted cache.

use std::sync::Arc;
use std::time::Duration;

use burnarr_burn::{
    Activity, Badge, BurnEvent, BurnHandle, BurnJob, BurnOptions, BurnSnapshot, CdText, Chosen,
    DiscCheck, DiscStatus, Done, Drive, DriveError, DriveInfo, Estimate, Failed, Footer,
    SessionEnd, SpeedOption, WritePart, cd_text_note, speed_options,
};
use burnarr_project::{ReadError, SECTORS_PER_SECOND, TrackId, time_text};
use burnarr_ui::{
    Alert, BadgeTone, BurnButton, Button, Check, Choice, Dialog, DialogTone, Icon, ModalOverlay,
    Progress, ProgressTone, ReadoutSelect, TrackedText, TypeStyle,
    tokens::{color, font, glow, radius, space, typography},
};
use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, IntoElement, PromptButton, PromptLevel, Render,
    SharedString, Task, Window, div, prelude::*, px, relative, svg,
};

use crate::main_window::BurnSetup;

/// How often the dialog takes in the burn's events: about once a frame.
pub const FRAME: Duration = Duration::from_millis(16);

/// How often setup asks each drive what's in it.
pub const POLL: Duration = Duration::from_secs(2);

/// One drive in setup: what it is and, once polled, what's in it.
struct SetupDrive {
    drive: Arc<dyn Drive>,
    info: DriveInfo,
    status: Option<DiscStatus>,
    cd_text: CdTextSupport,
}

/// What setup knows of whether a drive can write CD-Text. Each drive is
/// asked at most once while the dialog is open, and only when
/// there's CD-Text to write.
enum CdTextSupport {
    NotAsked,
    /// The drive is answering, off the UI thread.
    Asking {
        _answer: Task<()>,
    },
    /// What it said: `None` when it doesn't say.
    Answered(Option<bool>),
}

/// The badge's signal for each status.
fn badge_tone(badge: Badge) -> BadgeTone {
    match badge {
        Badge::Ready => BadgeTone::Ok,
        Badge::NoDisc => BadgeTone::Muted,
        Badge::NotBlank | Badge::Busy => BadgeTone::Warn,
        Badge::NotSupported => BadgeTone::Error,
    }
}

/// Where the dialog is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Setup,
    Converting {
        track: usize,
        of: usize,
    },
    Preparing,
    Writing {
        part: WritePart,
        fraction: f64,
        estimate: Option<Estimate>,
    },
    Finishing,
    /// Cancelled from Preparing on: waiting for the drive to stop. The
    /// progress stays at `percent`.
    Stopping {
        percent: u32,
    },
    Done(Done),
    Failed(Failed),
}

impl From<BurnEvent> for Phase {
    fn from(event: BurnEvent) -> Self {
        match event {
            BurnEvent::Converting { track, of } => Phase::Converting { track, of },
            BurnEvent::Preparing => Phase::Preparing,
            BurnEvent::Writing {
                part,
                fraction,
                estimate,
            } => Phase::Writing {
                part,
                fraction,
                estimate,
            },
            BurnEvent::Finishing => Phase::Finishing,
            BurnEvent::Done(done) => Phase::Done(done),
            BurnEvent::Failed(failure) => Phase::Failed(failure),
        }
    }
}

impl Phase {
    /// Whether the dialog can close: not while the burn runs.
    fn can_close(&self) -> bool {
        matches!(self, Phase::Setup | Phase::Done(_) | Phase::Failed(_))
    }

    /// Whether a burn is running and can still be cancelled.
    fn is_burning(&self) -> bool {
        matches!(
            self,
            Phase::Converting { .. } | Phase::Preparing | Phase::Writing { .. } | Phase::Finishing
        )
    }

    /// What the burn is doing, for Windows' desktop (see
    /// [`burnarr_burn::Desktop`]).
    fn activity(&self) -> Activity {
        match self {
            Phase::Setup => Activity::Idle,
            Phase::Converting { .. } => Activity::Converting,
            Phase::Preparing => Activity::Preparing,
            Phase::Writing { fraction, .. } => Activity::Writing {
                fraction: *fraction,
            },
            Phase::Finishing => Activity::Finishing,
            Phase::Stopping { percent } => Activity::Stopping {
                fraction: f64::from(*percent) / 100.,
            },
            Phase::Done(_) => Activity::Done,
            Phase::Failed(_) => Activity::Failed,
        }
    }

    /// What the dialog shows when the burn reports `event`. Once stopping,
    /// only the result gets through.
    fn after(&self, event: BurnEvent) -> Option<Phase> {
        let next = Phase::from(event);
        let result = matches!(next, Phase::Done(_) | Phase::Failed(_));
        (result || !matches!(self, Phase::Stopping { .. })).then_some(next)
    }
}

/// The danger confirm for cancelling once the drive has the disc.
const CONFIRM_CANCEL: &str = "Cancel this burn?";
const CONFIRM_CANCEL_DETAIL: &str = "Cancelling leaves this CD-R unusable.";
const CANCEL_BURN: usize = 0;

/// What the progress block shows while burning: the phase label, the whole
/// percentage, and the bar's signal. `None` outside the burn.
fn progress_of(phase: &Phase) -> Option<(String, u32, ProgressTone)> {
    match phase {
        Phase::Converting { track, of } => Some((
            format!("Converting track {track} of {of}"),
            ((track - 1) * 100 / (*of).max(1)) as u32,
            ProgressTone::Convert,
        )),
        Phase::Preparing => Some(("Preparing".into(), 0, ProgressTone::Burn)),
        Phase::Writing { part, fraction, .. } => Some((
            part.to_string(),
            (fraction * 100.).floor() as u32,
            ProgressTone::Burn,
        )),
        Phase::Finishing => Some(("Finishing".into(), 100, ProgressTone::Burn)),
        Phase::Stopping { percent } => Some(("Stopping".into(), *percent, ProgressTone::Burn)),
        Phase::Setup | Phase::Done(_) | Phase::Failed(_) => None,
    }
}

/// The footer's line while writing: the speed the drive is really writing
/// at and the time left at it ("Writing at 48× · about 2 min left"), once
/// it has been measured.
fn writing_hint(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Writing {
            estimate: Some(estimate),
            ..
        } => Some(estimate.to_string()),
        _ => None,
    }
}

pub enum BurnDialogEvent {
    /// Cancel, Back to project or Escape: the main window drops the dialog.
    Closed,
    /// The burn reached Done or Failed: the drive has let go.
    Ended,
}

pub struct BurnDialog {
    /// The Album title, else the project's name, for the summary well.
    title: SharedString,
    snapshot: BurnSnapshot,
    setup: BurnSetup,
    drives: Vec<SetupDrive>,
    /// The chosen drive's index.
    chosen: usize,
    /// Whether the user picked a drive; until then setup chooses the first
    /// ready one.
    picked: bool,
    /// The chosen drive's ready disc, once read; and which drive the read
    /// (finished or running) is for.
    check: Option<Result<DiscCheck, DriveError>>,
    checked: Option<usize>,
    /// The chosen write speed, an index into [`Self::speeds`].
    speed: usize,
    speed_open: bool,
    /// Eject when done: ticked each time the dialog opens, never saved.
    eject: bool,
    /// Write CD-Text: the same.
    cd_text: bool,
    phase: Phase,
    burn: Option<BurnHandle>,
    /// The thread letting go of a burn cancelled while converting: it waits
    /// for the burn's thread, then deletes the cache.
    cancelled: Option<std::thread::JoinHandle<()>>,
    /// Holds focus inside the dialog when no button has it, so Escape and
    /// Tab reach the modal.
    focus: FocusHandle,
    cancel_focus: FocusHandle,
    back_focus: FocusHandle,
    try_again_focus: FocusHandle,
    /// Setup's controls: one per drive card, then the write speed, Eject
    /// when done, Write CD-Text and Burn.
    drive_focus: Vec<FocusHandle>,
    speed_focus: FocusHandle,
    eject_focus: FocusHandle,
    cd_text_focus: FocusHandle,
    burn_focus: FocusHandle,
    _poll: Option<Task<()>>,
    _check: Option<Task<()>>,
    _events: Option<Task<()>>,
}

impl EventEmitter<BurnDialogEvent> for BurnDialog {}

impl BurnDialog {
    pub fn new(
        title: SharedString,
        snapshot: BurnSnapshot,
        setup: BurnSetup,
        cx: &mut Context<Self>,
    ) -> Self {
        let drives: Vec<SetupDrive> = setup
            .drives
            .drives()
            .into_iter()
            .map(|drive| SetupDrive {
                info: drive.info(),
                drive,
                status: None,
                cd_text: CdTextSupport::NotAsked,
            })
            .collect();
        let poll = (!drives.is_empty()).then(|| Self::poll(cx));
        let drive_focus = drives.iter().map(|_| cx.focus_handle()).collect();
        Self {
            title,
            snapshot,
            setup,
            drives,
            chosen: 0,
            picked: false,
            check: None,
            checked: None,
            speed: 0,
            speed_open: false,
            eject: BurnOptions::default().eject,
            cd_text: BurnOptions::default().cd_text,
            phase: Phase::Setup,
            burn: None,
            cancelled: None,
            focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            back_focus: cx.focus_handle(),
            try_again_focus: cx.focus_handle(),
            drive_focus,
            speed_focus: cx.focus_handle(),
            eject_focus: cx.focus_handle(),
            cd_text_focus: cx.focus_handle(),
            burn_focus: cx.focus_handle(),
            _poll: poll,
            _check: None,
            _events: None,
        }
    }

    /// Asks every drive what's in it now, then every [`POLL`], for as long
    /// as setup shows. The drives answer off the UI thread.
    fn poll(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(drives) = this.read_with(cx, |this, _| {
                    this.drives
                        .iter()
                        .map(|d| d.drive.clone())
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                let statuses = cx
                    .background_spawn(async move {
                        drives.iter().map(|d| d.status()).collect::<Vec<_>>()
                    })
                    .await;
                let polling = this.update(cx, |this, cx| this.take_statuses(statuses, cx));
                if !matches!(polling, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
    }

    /// Takes in a poll's statuses. Returns whether to keep polling.
    fn take_statuses(&mut self, statuses: Vec<DiscStatus>, cx: &mut Context<Self>) -> bool {
        if self.phase != Phase::Setup {
            return false;
        }
        for (drive, status) in self.drives.iter_mut().zip(statuses) {
            drive.status = Some(status);
        }
        if !self.picked
            && let Some(ready) = self
                .drives
                .iter()
                .position(|d| d.status.as_ref().is_some_and(DiscStatus::is_ready))
            && ready != self.chosen
        {
            self.choose(ready, cx);
        }
        self.check_disc(cx);
        cx.notify();
        true
    }

    /// Chooses drive `ix`: its disc is read afresh, and the speed goes back
    /// to MAX.
    fn choose(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix != self.chosen {
            self.chosen = ix;
            self.check = None;
            self.checked = None;
            self._check = None;
            self.speed = 0;
            self.speed_open = false;
        }
        self.check_disc(cx);
        cx.notify();
    }

    /// Reads the chosen drive's disc (what it holds, its speeds) once it's
    /// ready; forgets it when it no longer is.
    fn check_disc(&mut self, cx: &mut Context<Self>) {
        let Some(chosen) = self.drives.get(self.chosen) else {
            return;
        };
        let ready = chosen.status.as_ref().is_some_and(DiscStatus::is_ready);
        if !ready {
            self.check = None;
            self.checked = None;
            self._check = None;
            self.speed = 0;
            return;
        }
        if self.checked == Some(self.chosen) {
            return;
        }
        let ix = self.chosen;
        let drive = chosen.drive.clone();
        self.checked = Some(ix);
        self._check = Some(cx.spawn(async move |this, cx| {
            let check = cx
                .background_spawn(async move { DiscCheck::read(&*drive) })
                .await;
            this.update(cx, |this, cx| {
                if this.checked == Some(ix) {
                    this.check = Some(check);
                    this.ask_about_cd_text(cx);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// What a burn started now runs with.
    fn burn_options(&self) -> BurnOptions {
        BurnOptions {
            speed: self
                .speeds()
                .get(self.speed)
                .map(|option| option.speed)
                .unwrap_or_default(),
            eject: self.eject,
            cd_text: self.cd_text,
        }
    }

    /// The CD-Text a burn started now would write.
    fn cd_text_to_write(&self) -> Option<&CdText> {
        self.burn_options().cd_text_of(&self.snapshot)
    }

    /// Asks the chosen drive whether it can write CD-Text, once, off the UI
    /// thread and apart from the polls: only when there is some to write,
    /// and after the disc has been read, so it holds up neither.
    fn ask_about_cd_text(&mut self, cx: &mut Context<Self>) {
        if self.cd_text_to_write().is_none() || self.check.is_none() {
            return;
        }
        let ix = self.chosen;
        let Some(chosen) = self.drives.get_mut(ix) else {
            return;
        };
        if !matches!(chosen.cd_text, CdTextSupport::NotAsked) {
            return;
        }
        let drive = chosen.drive.clone();
        let answer = cx.spawn(async move |this, cx| {
            let takes = cx
                .background_spawn(async move { drive.takes_cd_text() })
                .await;
            this.update(cx, |this, cx| {
                this.drives[ix].cd_text = CdTextSupport::Answered(takes);
                cx.notify();
            })
            .ok();
        });
        chosen.cd_text = CdTextSupport::Asking { _answer: answer };
    }

    /// What setup says about the CD-Text to write and the chosen drive, if
    /// anything. It never turns Burn off.
    pub fn cd_text_note(&self) -> Option<&'static str> {
        let takes = match self.drives.get(self.chosen)?.cd_text {
            CdTextSupport::Answered(takes) => takes,
            CdTextSupport::NotAsked | CdTextSupport::Asking { .. } => None,
        };
        cd_text_note(self.cd_text_to_write(), takes)
    }

    /// The setup footer: how the project fits, or why Burn is off.
    pub fn footer(&self) -> Footer {
        let chosen = self.drives.get(self.chosen).map(|d| Chosen {
            letter: &d.info.letter,
            status: d.status.as_ref(),
            check: self.check.as_ref(),
        });
        Footer::new(chosen, self.snapshot.layout().used_sectors())
    }

    /// MAX, then the chosen disc's speeds.
    fn speeds(&self) -> Vec<SpeedOption> {
        match &self.check {
            Some(Ok(check)) => speed_options(&check.write_speeds),
            _ => speed_options(&[]),
        }
    }

    #[cfg(test)]
    pub fn badges(&self) -> Vec<Option<Badge>> {
        self.drives
            .iter()
            .map(|d| d.status.as_ref().map(DiscStatus::badge))
            .collect()
    }

    #[cfg(test)]
    pub fn chosen(&self) -> Option<usize> {
        (!self.drives.is_empty()).then_some(self.chosen)
    }

    #[cfg(test)]
    pub fn speed_labels(&self) -> Vec<String> {
        self.speeds().into_iter().map(|s| s.label).collect()
    }

    /// The chosen write speed, an index into [`Self::speed_labels`].
    #[cfg(test)]
    pub fn speed(&self) -> usize {
        self.speed
    }

    #[cfg(test)]
    pub fn eject(&self) -> bool {
        self.eject
    }

    #[cfg(test)]
    pub fn writes_cd_text(&self) -> bool {
        self.cd_text
    }

    /// Focus it when the dialog opens, so its keys work.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// What the burn is doing, for Windows' desktop.
    pub fn activity(&self) -> Activity {
        self.phase.activity()
    }

    /// What ends the running burn if Windows ends the session.
    pub fn session_end(&self) -> Option<SessionEnd> {
        self.burn.as_ref().map(BurnHandle::session_end)
    }

    /// Whether a cancelled burn is waiting for the drive to let go.
    pub fn is_stopping(&self) -> bool {
        matches!(self.phase, Phase::Stopping { .. })
    }

    #[cfg(test)]
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    #[cfg(test)]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[cfg(test)]
    pub fn summary(&self) -> String {
        self.snapshot.summary()
    }

    #[cfg(test)]
    pub fn cache_dir(&self) -> Option<std::path::PathBuf> {
        self.burn.as_ref()?.cache_dir()
    }

    /// The track that couldn't be converted, if that's why the burn
    /// failed, and why: the main window shows it as an error row.
    pub fn unreadable_track(&self) -> Option<(TrackId, ReadError)> {
        let Phase::Failed(failed) = &self.phase else {
            return None;
        };
        let (number, error) = failed.unreadable_track()?;
        let track = self.snapshot.tracks().get(number - 1)?;
        Some((track.id, error))
    }

    /// The drive to burn to, when Burn is on.
    fn drive(&self) -> Option<Arc<dyn Drive>> {
        if self.footer().reason().is_some() {
            return None;
        }
        self.drives.get(self.chosen).map(|d| d.drive.clone())
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.phase.can_close() {
            cx.emit(BurnDialogEvent::Closed);
        }
    }

    /// Cancel while burning. Converting stops at once and goes back to
    /// setup; once the drive has the disc, it asks first.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.phase.is_burning() {
            return;
        }
        if matches!(self.phase, Phase::Converting { .. })
            && self.burn.as_ref().is_some_and(BurnHandle::stop_converting)
        {
            self.back_to_setup(window, cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Critical,
            CONFIRM_CANCEL,
            Some(CONFIRM_CANCEL_DETAIL),
            &[
                PromptButton::ok("Cancel burn"),
                PromptButton::cancel("Keep burning"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                if answer == Ok(CANCEL_BURN) {
                    this.stop(cx);
                }
                window.focus(&this.focus, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The window is closing. A burn still converting stops as Cancel
    /// stops it, and setup comes back. Returns whether the window can go
    /// on closing without asking about the disc: false once the drive has
    /// the disc, or while it stops.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.phase, Phase::Converting { .. })
            && self.burn.as_ref().is_some_and(BurnHandle::stop_converting)
        {
            self.back_to_setup(window, cx);
            return true;
        }
        self.phase.can_close()
    }

    /// Cancels the running burn, which ruins the disc once the drive has it,
    /// and waits in Stopping for the drive to let go. Stop and close comes
    /// through here too.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if !self.phase.is_burning() {
            return;
        }
        let Some(burn) = &self.burn else {
            return;
        };
        burn.cancel();
        let percent = progress_of(&self.phase).map_or(0, |(_, percent, _)| percent);
        self.phase = Phase::Stopping { percent };
        cx.notify();
    }

    /// Try again: back to setup, keeping the failed burn so the next Burn
    /// reuses its converted cache. The disc is read afresh.
    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Failed(failed) = &self.phase else {
            return;
        };
        if !failed.can_try_again() {
            return;
        }
        self._events = None;
        self.phase = Phase::Setup;
        self.check = None;
        self.checked = None;
        if !self.drives.is_empty() {
            self._poll = Some(Self::poll(cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// After a cancel while converting: the burn's thread ends at its next
    /// block, then its cache is deleted, off the UI thread.
    fn back_to_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._events = None;
        if let Some(burn) = self.burn.take() {
            self.cancelled = std::thread::Builder::new()
                .name("burnarr cancel".into())
                .spawn(move || drop(burn))
                .ok();
        }
        self.phase = Phase::Setup;
        // Setup is back: so is its polling.
        if !self.drives.is_empty() {
            self._poll = Some(Self::poll(cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Waits until a burn cancelled while converting has ended and its
    /// cache is deleted.
    #[cfg(test)]
    pub fn wait_for_cancelled_burn(&mut self) {
        if let Some(cancelled) = self.cancelled.take() {
            cancelled.join().ok();
        }
    }

    /// Burn: runs the whole pipeline on the burn's own thread. Its events
    /// come back through a channel that a task here drains.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drive) = self.drive() else {
            return;
        };
        if self.phase != Phase::Setup {
            return;
        }
        let options = self.burn_options();
        // Setup is gone: so is its polling.
        self._poll = None;
        self._check = None;
        self.speed_open = false;
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let root = self.setup.cache_root.clone();
        #[cfg(test)]
        let observer = self.setup.observer.clone();
        let sink = move |event: BurnEvent| {
            #[cfg(test)]
            let seen = event.clone();
            tx.unbounded_send(event).ok();
            #[cfg(test)]
            if let Some(observer) = &observer {
                observer(&seen);
            }
        };
        // After Try again, the last burn's converted tracks carry over.
        let reused = self.burn.as_ref().is_some_and(BurnHandle::is_converted);
        self.burn = Some(match self.burn.take() {
            Some(previous) => previous.try_again(drive, options, sink),
            None => BurnJob::start_in(&root, drive, self.snapshot.clone(), options, sink),
        });
        // Drained once a frame rather than awaited: progress arrives faster
        // than it's worth drawing, and nothing wakes the UI thread from the
        // burn's thread. Awaiting the channel (`rx.next().await`) would be
        // event-driven, but then the burn's thread wakes this task, and
        // GPUI's test scheduler fails every Burn dialog test with "Detected
        // activity on thread "burnarr burn" ... Your test is not
        // deterministic" (tried in the MVP review). A 16 ms timer costs next
        // to nothing while a burn runs and keeps the tests deterministic.
        self._events = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let mut latest = None;
                let ended = loop {
                    match rx.try_recv() {
                        Ok(event) => latest = Some(event),
                        Err(error) => break error.is_closed(),
                    }
                };
                if let Some(event) = latest {
                    let applied = this.update_in(cx, |this, window, cx| {
                        let Some(next) = this.phase.after(event) else {
                            return;
                        };
                        this.phase = next;
                        match &this.phase {
                            Phase::Failed(failed) if failed.can_try_again() => {
                                window.focus(&this.try_again_focus, cx)
                            }
                            Phase::Done(_) | Phase::Failed(_) => window.focus(&this.back_focus, cx),
                            _ => {}
                        }
                        if matches!(this.phase, Phase::Done(_) | Phase::Failed(_)) {
                            cx.emit(BurnDialogEvent::Ended);
                        }
                        cx.notify();
                    });
                    if applied.is_err() {
                        break;
                    }
                }
                if ended {
                    break;
                }
                cx.background_executor().timer(FRAME).await;
            }
        }));
        self.phase = if reused {
            Phase::Preparing
        } else {
            Phase::Converting {
                track: 1,
                of: self.snapshot.tracks().len(),
            }
        };
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The summary well: the Album title, else the project's name, and "8 TRK · 33:32 · GAPLESS".
    fn summary_well(&self) -> impl IntoElement {
        let readout = TypeStyle {
            size: px(24.),
            ..typography::READOUT
        };
        div()
            .debug_selector(|| "burn-summary".into())
            .flex()
            .flex_wrap()
            .justify_between()
            .gap(space::S3)
            .px(px(18.))
            .py(px(14.))
            .bg(color::DENIM_900)
            .border_1()
            .border_color(color::DENIM_500)
            .rounded(radius::MD)
            .child(TrackedText::new(self.title.to_uppercase(), readout).color(color::TEXT_PRIMARY))
            .child(TrackedText::new(self.snapshot.summary(), readout).color(color::NEON_OK))
    }

    /// The drives, as choice cards with their badges.
    fn drive_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let legend = TrackedText::new("Choose a drive with a blank disc", typography::LABEL)
            .color(color::TEXT_MUTED);
        let count = self.drives.len();
        div()
            .id("burn-drives")
            .role(gpui::Role::RadioGroup)
            // A radio group: Tab reaches the chosen card, the arrows move
            // the choice.
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.modifiers.modified() || count == 0 {
                        return;
                    }
                    let next = match event.keystroke.key.as_str() {
                        "up" | "left" => this.chosen.saturating_sub(1),
                        "down" | "right" => (this.chosen + 1).min(count - 1),
                        _ => return,
                    };
                    cx.stop_propagation();
                    this.picked = true;
                    this.choose(next, cx);
                    window.focus(&this.drive_focus[next], cx);
                }),
            )
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(legend)
            .when(self.drives.is_empty(), |el| {
                el.child(
                    typography::BODY
                        .apply(div())
                        .debug_selector(|| "burn-no-drive".into())
                        .text_color(color::TEXT_MUTED)
                        .child("No drive that can burn CDs"),
                )
            })
            .children(self.drives.iter().enumerate().map(|(ix, drive)| {
                let chosen = ix == self.chosen;
                let detail = drive.status.as_ref().map(|status| {
                    match (&self.check, chosen && status.is_ready()) {
                        (Some(Ok(check)), true) => format!(
                            "{} · {}",
                            status.detail(),
                            time_text(check.holds() / SECTORS_PER_SECOND)
                        ),
                        _ => status.detail().to_owned(),
                    }
                });
                Choice::new(
                    format!("burn-drive-{ix}"),
                    drive.info.letter.clone(),
                    drive.info.name.clone(),
                    chosen,
                )
                .focus(&self.drive_focus[ix])
                .when_some(detail, Choice::detail)
                .when_some(drive.status.as_ref(), |card, status| {
                    let badge = status.badge();
                    card.badge(burnarr_ui::Badge::new(badge.label(), badge_tone(badge)))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.picked = true;
                    this.choose(ix, cx);
                }))
            }))
    }

    /// Write speed, Eject when done and Write CD-Text.
    fn options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let labels = self
            .speeds()
            .into_iter()
            .map(|option| SharedString::from(option.label))
            .collect();
        div()
            .flex()
            .items_end()
            .gap(space::S4)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .flex_1()
                    .child(
                        TrackedText::new("Write speed", typography::LABEL).color(color::TEXT_MUTED),
                    )
                    .child(
                        ReadoutSelect::new("burn-speed", "Write speed", labels, self.speed)
                            .focus(&self.speed_focus)
                            .open(self.speed_open)
                            .on_open(cx.listener(|this, open: &bool, _, cx| {
                                this.speed_open = *open;
                                cx.notify();
                            }))
                            .on_select(cx.listener(|this, ix: &usize, _, cx| {
                                this.speed = *ix;
                                this.speed_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div().flex_1().child(
                    Check::new("burn-eject", "Eject when done", self.eject)
                        .focus(&self.eject_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.eject = !this.eject;
                            cx.notify();
                        })),
                ),
            )
            .child(
                div().flex_1().child(
                    Check::new("burn-cd-text", "Write CD-Text", self.cd_text)
                        .focus(&self.cd_text_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cd_text = !this.cd_text;
                            this.ask_about_cd_text(cx);
                            cx.notify();
                        })),
                ),
            )
    }

    /// The burn's progress: phase label, percentage, bar, current track.
    fn progress_block(&self, label: String, percent: u32, tone: ProgressTone) -> impl IntoElement {
        let (signal, glow_color) = match tone {
            ProgressTone::Burn => (color::NEON_BURN, color::NEON_BURN_GLOW),
            ProgressTone::Convert => (color::NEON_CYAN, color::NEON_CYAN_GLOW),
        };
        let track = match &self.phase {
            Phase::Writing {
                part: WritePart::Track { number, .. },
                ..
            } => self
                .snapshot
                .tracks()
                .get(number - 1)
                .map(|t| format!("{number:02} · {}", t.title.to_uppercase())),
            _ => None,
        };
        let disc_involved = tone == ProgressTone::Burn;
        let stopping = self.is_stopping();
        let note = if stopping {
            "Stopping… the drive may take a few minutes"
        } else {
            "Keep the computer awake and the drive closed. Cancelling now leaves an unusable CD-R."
        };
        div()
            .debug_selector(|| "burn-progress".into())
            .flex()
            .flex_col()
            .gap(px(18.))
            .py(px(10.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .gap(space::S4)
                    .child(TrackedText::new(label, typography::LABEL).color(color::TEXT_MUTED))
                    .child(
                        TrackedText::new(
                            format!("{percent}%"),
                            TypeStyle {
                                size: px(48.),
                                line_height: 1.,
                                ..typography::READOUT_LG
                            },
                        )
                        .color(signal)
                        .glow(glow_color, glow::SOFT_BLUR),
                    ),
            )
            .child(Progress::new(percent as f32 / 100., tone))
            .when_some(track, |el, track| {
                el.child(
                    TrackedText::new(
                        track,
                        TypeStyle {
                            size: px(24.),
                            ..typography::READOUT
                        },
                    )
                    .color(color::TEXT_MUTED),
                )
            })
            .when(disc_involved, |el| {
                el.child(
                    div()
                        .when(stopping, |el| el.debug_selector(|| "burn-stopping".into()))
                        .font_family(font::UI)
                        .text_size(px(14.))
                        .text_color(if stopping {
                            color::TEXT_PRIMARY
                        } else {
                            color::TEXT_MUTED
                        })
                        .child(note),
                )
            })
    }

    fn done_block(&self, done: &Done) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::S3)
            .py(px(18.))
            .child(
                svg()
                    .path(Icon::CheckCircle.path())
                    .size(px(56.))
                    .text_color(color::NEON_OK),
            )
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .text_size(px(26.))
                    .line_height(relative(1.1))
                    .text_color(color::NEON_OK)
                    .child("Disc ready"),
            )
            .child(
                typography::BODY
                    .apply(div())
                    .debug_selector(|| "burn-done".into())
                    .text_color(color::TEXT_BODY)
                    .child(done.message()),
            )
            .when_some(done.note(), |el, note| {
                el.child(
                    typography::SMALL
                        .apply(div())
                        .debug_selector(|| "burn-done-note".into())
                        .text_color(color::TEXT_MUTED)
                        .child(note),
                )
            })
    }

    /// Back to project: primary, unless Try again is offered beside it.
    fn back_button(&self, primary: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let button = if primary {
            Button::primary("burn-back", "Back to project")
        } else {
            Button::secondary("burn-back", "Back to project")
        };
        div().debug_selector(|| "burn-back".into()).child(
            button
                .focus(&self.back_focus)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
        )
    }

    fn try_again_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().debug_selector(|| "burn-try-again".into()).child(
            Button::primary("burn-try-again", "Try again")
                .focus(&self.try_again_focus)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.try_again(window, cx)),
                ),
        )
    }
}

impl Render for BurnDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut dialog = Dialog::new("Burn disc")
            .tone(DialogTone::Burn)
            .icon(Icon::Burn)
            .title_selector("burn-title");
        let mut focus_order = Vec::new();
        match self.phase.clone() {
            Phase::Setup => {
                let footer = self.footer();
                let reason = footer.reason().map(str::to_owned);
                let footer_color = if reason.is_some() {
                    color::NEON_WARN
                } else {
                    color::TEXT_MUTED
                };
                dialog = dialog
                    .child(self.summary_well())
                    .child(self.drive_picker(cx))
                    .when_some(self.cd_text_note(), |dialog, note| {
                        dialog.child(
                            typography::SMALL
                                .apply(div())
                                .debug_selector(|| "burn-cd-text-note".into())
                                .text_color(color::TEXT_MUTED)
                                .child(note),
                        )
                    })
                    .when(!self.drives.is_empty(), |dialog| {
                        dialog.child(self.options(cx))
                    })
                    .status(
                        div()
                            .debug_selector(|| "burn-footer".into())
                            .text_color(footer_color)
                            .child(footer.text().to_owned()),
                    )
                    .action(
                        div().debug_selector(|| "burn-cancel".into()).child(
                            Button::secondary("burn-cancel", "Cancel")
                                .focus(&self.cancel_focus)
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx)),
                                ),
                        ),
                    )
                    .action(
                        BurnButton::new("burn-start")
                            .focus(&self.burn_focus)
                            .disabled_because(reason.clone())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.start(window, cx)
                            })),
                    );
                // Reading order: the chosen drive, the options, Cancel,
                // then Burn while it's on.
                focus_order.extend(self.drive_focus.get(self.chosen).cloned());
                if !self.drives.is_empty() {
                    focus_order.push(self.speed_focus.clone());
                    focus_order.push(self.eject_focus.clone());
                    focus_order.push(self.cd_text_focus.clone());
                }
                focus_order.push(self.cancel_focus.clone());
                if reason.is_none() {
                    focus_order.push(self.burn_focus.clone());
                }
            }
            Phase::Done(done) => {
                dialog = dialog
                    .child(self.done_block(&done))
                    .action(self.back_button(true, cx));
                focus_order.push(self.back_focus.clone());
            }
            Phase::Failed(failed) => {
                let alert = Alert::error(failed.title()).body(failed.body());
                let try_again = failed.can_try_again();
                dialog = dialog
                    .child(div().debug_selector(|| "burn-failed".into()).child(alert))
                    .action(self.back_button(!try_again, cx));
                focus_order.push(self.back_focus.clone());
                if try_again {
                    dialog = dialog.action(self.try_again_button(cx));
                    focus_order.push(self.try_again_focus.clone());
                }
            }
            burning => {
                if let Some((label, percent, tone)) = progress_of(&burning) {
                    dialog = dialog.child(self.progress_block(label, percent, tone));
                }
                if let Some(hint) = writing_hint(&burning) {
                    dialog = dialog.status(
                        div()
                            .debug_selector(|| "burn-estimate".into())
                            .text_color(color::TEXT_MUTED)
                            .child(hint),
                    );
                }
                // Stopping has nothing to click: the drive decides when.
                if burning.is_burning() {
                    dialog = dialog.action(
                        div().debug_selector(|| "burn-cancel".into()).child(
                            Button::secondary("burn-cancel", "Cancel")
                                .focus(&self.cancel_focus)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.cancel(window, cx)
                                })),
                        ),
                    );
                    focus_order.push(self.cancel_focus.clone());
                }
            }
        }
        let view = cx.weak_entity();
        ModalOverlay::new("burn-overlay")
            .focus_order(focus_order)
            .on_dismiss(move |_, cx| {
                view.update(cx, |this, cx| this.close(cx)).ok();
            })
            .child(
                div()
                    .track_focus(&self.focus)
                    .w_full()
                    .max_w(px(720.))
                    .flex()
                    .justify_center()
                    .child(dialog),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converting_is_cyan_and_counts_the_tracks_already_converted() {
        assert_eq!(
            progress_of(&Phase::Converting { track: 3, of: 8 }),
            Some(("Converting track 3 of 8".into(), 25, ProgressTone::Convert))
        );
    }

    #[test]
    fn writing_is_orange_with_the_whole_percentage_rounded_down() {
        let phase = Phase::Writing {
            part: WritePart::Track { number: 4, of: 8 },
            fraction: 0.6199,
            estimate: None,
        };
        assert_eq!(
            progress_of(&phase),
            Some(("Writing track 4 of 8".into(), 61, ProgressTone::Burn))
        );
    }

    #[test]
    fn writing_shows_the_measured_speed_and_time_left_once_known() {
        let writing = |estimate| Phase::Writing {
            part: WritePart::LeadIn,
            fraction: 0.1,
            estimate,
        };
        assert_eq!(writing_hint(&writing(None)), None);
        let estimate = Estimate::new(3_600., Duration::from_secs(125));
        assert_eq!(
            writing_hint(&writing(Some(estimate))).as_deref(),
            Some("Writing at 48× · about 2 min left")
        );
        assert_eq!(writing_hint(&Phase::Finishing), None);
        assert_eq!(writing_hint(&Phase::Stopping { percent: 3 }), None);
    }

    #[test]
    fn preparing_and_finishing_bracket_the_write() {
        assert_eq!(
            progress_of(&Phase::Preparing),
            Some(("Preparing".into(), 0, ProgressTone::Burn))
        );
        assert_eq!(
            progress_of(&Phase::Finishing),
            Some(("Finishing".into(), 100, ProgressTone::Burn))
        );
        assert_eq!(progress_of(&Phase::Setup), None);
    }

    #[test]
    fn stopping_keeps_the_percentage_it_was_cancelled_at() {
        assert_eq!(
            progress_of(&Phase::Stopping { percent: 61 }),
            Some(("Stopping".into(), 61, ProgressTone::Burn))
        );
    }

    #[test]
    fn stopping_still_holds_the_disc_on_the_desktop_at_its_percentage() {
        assert_eq!(
            Phase::Stopping { percent: 40 }.activity(),
            Activity::Stopping { fraction: 0.4 }
        );
        assert_eq!(Phase::Setup.activity(), Activity::Idle);
    }

    #[test]
    fn once_stopping_only_the_result_gets_through() {
        let stopping = Phase::Stopping { percent: 40 };
        let writing = BurnEvent::Writing {
            part: WritePart::LeadOut,
            fraction: 0.9,
            estimate: None,
        };
        assert_eq!(stopping.after(writing.clone()), None);
        assert_eq!(stopping.after(BurnEvent::Finishing), None);
        let cancelled = Failed {
            failure: burnarr_burn::Failure::Cancelled,
            drive: "E:".into(),
            rewritable: false,
            at: burnarr_burn::Stage::LeadIn,
        };
        assert_eq!(
            stopping.after(BurnEvent::Failed(cancelled.clone())),
            Some(Phase::Failed(cancelled))
        );
        assert!(Phase::Preparing.after(writing).is_some());
    }
}
