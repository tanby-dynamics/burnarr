//! The Burn dialog: setup, then the burn's phases (Converting, Preparing,
//! Writing, Finishing), then Done or Failed, all in one modal over the main
//! window. It owns the burn, and so the burn's cache: closing the dialog
//! drops both.
//!
//! Cancel while converting stops the burn and goes back to setup. From
//! Preparing on, Cancel asks first (the disc will be ruined), then the
//! dialog waits in Stopping, with nothing to click, until the drive lets go
//! and the burn fails as cancelled.

use std::sync::Arc;
use std::time::Duration;

use burnarr_burn::{
    BurnEvent, BurnHandle, BurnJob, BurnSnapshot, DiscState, Done, Drive, Failure, WritePart,
};
use burnarr_ui::{
    Alert, BurnButton, Button, Dialog, DialogTone, Icon, ModalOverlay, Progress, ProgressTone,
    TrackedText, TypeStyle,
    tokens::{color, font, glow, radius, space, typography},
};
use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, IntoElement, PromptButton, PromptLevel, Render,
    SharedString, Task, Window, div, prelude::*, px, relative, svg,
};

use crate::main_window::BurnSetup;

/// How often the dialog takes in the burn's events: about once a frame.
pub const FRAME: Duration = Duration::from_millis(16);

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
    },
    Finishing,
    /// Cancelled from Preparing on: waiting for the drive to stop. The
    /// progress stays at `percent`.
    Stopping {
        percent: u32,
    },
    Done(Done),
    Failed(Failure),
}

impl From<BurnEvent> for Phase {
    fn from(event: BurnEvent) -> Self {
        match event {
            BurnEvent::Converting { track, of } => Phase::Converting { track, of },
            BurnEvent::Preparing => Phase::Preparing,
            BurnEvent::Writing { part, fraction } => Phase::Writing { part, fraction },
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
        Phase::Writing { part, fraction } => Some((
            part.to_string(),
            (fraction * 100.).floor() as u32,
            ProgressTone::Burn,
        )),
        Phase::Finishing => Some(("Finishing".into(), 100, ProgressTone::Burn)),
        Phase::Stopping { percent } => Some(("Stopping".into(), *percent, ProgressTone::Burn)),
        Phase::Setup | Phase::Done(_) | Phase::Failed(_) => None,
    }
}

/// The Failed screen's alert: a title naming the kind, then a body saying
/// what happened and what to do. Only a cancel has its body yet; #34 fills
/// in the rest.
fn failure_copy(failure: &Failure) -> (&'static str, Option<&'static str>) {
    if failure.is_cancelled() && failure.disc() == DiscState::Ruined {
        return (
            "Burn cancelled · this CD-R can't be used",
            Some("Insert a new blank CD-R to burn again."),
        );
    }
    match failure.disc() {
        DiscState::Untouched => ("Burn stopped · the disc wasn't touched", None),
        DiscState::Ruined => ("Burn failed · this CD-R can't be used", None),
    }
}

pub enum BurnDialogEvent {
    /// Cancel, Back to project or Escape: the main window drops the dialog.
    Closed,
}

pub struct BurnDialog {
    /// The project's name, for the summary well.
    name: String,
    snapshot: BurnSnapshot,
    setup: BurnSetup,
    drives: Vec<Arc<dyn Drive>>,
    phase: Phase,
    burn: Option<BurnHandle>,
    /// Holds focus inside the dialog when no button has it, so Escape and
    /// Tab reach the modal.
    focus: FocusHandle,
    cancel_focus: FocusHandle,
    back_focus: FocusHandle,
    _events: Option<Task<()>>,
}

impl EventEmitter<BurnDialogEvent> for BurnDialog {}

impl BurnDialog {
    pub fn new(
        name: String,
        snapshot: BurnSnapshot,
        setup: BurnSetup,
        cx: &mut Context<Self>,
    ) -> Self {
        let drives = setup.drives.drives();
        Self {
            name,
            snapshot,
            setup,
            drives,
            phase: Phase::Setup,
            burn: None,
            focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            back_focus: cx.focus_handle(),
            _events: None,
        }
    }

    /// Focus it when the dialog opens, so its keys work.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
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
    pub fn summary(&self) -> String {
        self.snapshot.summary()
    }

    #[cfg(test)]
    pub fn cache_dir(&self) -> Option<std::path::PathBuf> {
        self.burn.as_ref()?.cache_dir()
    }

    /// The drive to burn to: the first one, until setup offers a choice.
    fn drive(&self) -> Option<Arc<dyn Drive>> {
        self.drives.first().cloned()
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

    /// Cancels the running burn, which ruins the disc once the drive has it,
    /// and waits in Stopping for the drive to let go. Closing the window
    /// mid-burn (#38) comes through here too.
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

    /// After a cancel while converting: the burn's thread ends at its next
    /// block, then its cache is deleted, off the UI thread.
    fn back_to_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._events = None;
        if let Some(burn) = self.burn.take() {
            std::thread::Builder::new()
                .name("burnarr cancel".into())
                .spawn(move || drop(burn))
                .ok();
        }
        self.phase = Phase::Setup;
        window.focus(&self.focus, cx);
        cx.notify();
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
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let root = self.setup.cache_root.clone();
        #[cfg(test)]
        let observer = self.setup.observer.clone();
        self.burn = Some(BurnJob::start_in(
            &root,
            drive,
            self.snapshot.clone(),
            move |event| {
                #[cfg(test)]
                let seen = event.clone();
                tx.unbounded_send(event).ok();
                #[cfg(test)]
                if let Some(observer) = &observer {
                    observer(&seen);
                }
            },
        ));
        // Drained once a frame rather than awaited: progress arrives faster
        // than it's worth drawing, and nothing wakes the UI thread from the
        // burn's thread.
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
                        if matches!(this.phase, Phase::Done(_) | Phase::Failed(_)) {
                            window.focus(&this.back_focus, cx);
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
        self.phase = Phase::Converting {
            track: 1,
            of: self.snapshot.tracks().len(),
        };
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The summary well: the project's name, and "8 TRK · 33:32 · GAPLESS".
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
            .child(TrackedText::new(self.name.to_uppercase(), readout).color(color::TEXT_PRIMARY))
            .child(TrackedText::new(self.snapshot.summary(), readout).color(color::NEON_OK))
    }

    /// The drives, as choice cards; the first is the one burned to.
    fn drive_picker(&self) -> impl IntoElement {
        let legend = TrackedText::new("Choose a drive with a blank disc", typography::LABEL)
            .color(color::TEXT_MUTED);
        div()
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
                let info = drive.info();
                choice(ix, info.letter, info.name, ix == 0)
            }))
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
    }

    fn back_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().debug_selector(|| "burn-back".into()).child(
            Button::primary("burn-back", "Back to project")
                .focus(&self.back_focus)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
        )
    }
}

/// `.choice`: one drive. Only the first can be chosen until setup gains
/// badges and picking (#33).
fn choice(ix: usize, letter: String, name: String, checked: bool) -> impl IntoElement {
    let ring = if checked {
        color::NEON_CYAN
    } else {
        color::DENIM_300
    };
    div()
        .debug_selector(move || format!("burn-drive-{ix}"))
        .flex()
        .items_center()
        .gap(px(14.))
        .min_h(px(68.))
        .px(space::S4)
        .py(space::S3)
        .border_2()
        .rounded(radius::MD)
        .map(|el| {
            if checked {
                el.border_color(color::NEON_CYAN).bg(color::DENIM_600)
            } else {
                el.border_color(color::DENIM_500).bg(color::DENIM_900)
            }
        })
        .child(
            div()
                .flex_none()
                .size(px(20.))
                .rounded(radius::PILL)
                .border_2()
                .border_color(ring)
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |el| {
                    el.child(
                        div()
                            .size(px(10.))
                            .rounded(radius::PILL)
                            .bg(color::NEON_CYAN),
                    )
                }),
        )
        .child(
            div().w(px(40.)).flex_none().child(
                TrackedText::new(
                    letter,
                    TypeStyle {
                        size: px(34.),
                        line_height: 1.,
                        ..typography::READOUT
                    },
                )
                .color(ring),
            ),
        )
        .child(
            typography::ROW_TITLE
                .apply(div())
                .flex_1()
                .min_w_0()
                .child(SharedString::from(name)),
        )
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
                let reason = self
                    .drives
                    .is_empty()
                    .then_some("Connect a drive that can burn CDs");
                dialog = dialog
                    .child(self.summary_well())
                    .child(self.drive_picker())
                    .when_some(reason, |dialog, reason| {
                        dialog.status(div().text_color(color::NEON_WARN).child(reason))
                    })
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
                            .disabled_because(reason)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.start(window, cx)
                            })),
                    );
                focus_order.push(self.cancel_focus.clone());
            }
            Phase::Done(done) => {
                dialog = dialog
                    .child(self.done_block(&done))
                    .action(self.back_button(cx));
                focus_order.push(self.back_focus.clone());
            }
            Phase::Failed(failure) => {
                let (title, body) = failure_copy(&failure);
                let alert = Alert::error(title);
                let alert = match body {
                    Some(body) => alert.body(body),
                    None => alert,
                };
                dialog = dialog
                    .child(div().debug_selector(|| "burn-failed".into()).child(alert))
                    .action(self.back_button(cx));
                focus_order.push(self.back_focus.clone());
            }
            burning => {
                if let Some((label, percent, tone)) = progress_of(&burning) {
                    dialog = dialog.child(self.progress_block(label, percent, tone));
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
        };
        assert_eq!(
            progress_of(&phase),
            Some(("Writing track 4 of 8".into(), 61, ProgressTone::Burn))
        );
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
    fn once_stopping_only_the_result_gets_through() {
        let stopping = Phase::Stopping { percent: 40 };
        let writing = BurnEvent::Writing {
            part: WritePart::LeadOut,
            fraction: 0.9,
        };
        assert_eq!(stopping.after(writing.clone()), None);
        assert_eq!(stopping.after(BurnEvent::Finishing), None);
        assert_eq!(
            stopping.after(BurnEvent::Failed(Failure::Cancelled)),
            Some(Phase::Failed(Failure::Cancelled))
        );
        assert!(Phase::Preparing.after(writing).is_some());
    }

    #[test]
    fn a_cancelled_write_fails_with_the_cancelled_title_and_body() {
        let failure = Failure::Write(burnarr_burn::WriteFailure {
            disc: DiscState::Ruined,
            error: burnarr_burn::DriveError::Cancelled,
        });
        assert_eq!(
            failure_copy(&failure),
            (
                "Burn cancelled · this CD-R can't be used",
                Some("Insert a new blank CD-R to burn again.")
            )
        );
    }
}
