//! The preview deck at the left of the footer bar: what is previewing, its
//! play/pause button and a scrubber to seek it. It controls the same
//! preview as the rows' buttons (see `preview.rs`).

use std::time::Duration;

use burnarr_preview::PreviewState;
use burnarr_ui::{
    FocusNextControl, FocusPreviousControl, PreviewDeck, PreviewLook, Scrubber, Seek,
};
use gpui::{App, ClickEvent, Context, IntoElement, KeyBinding, Window, prelude::*};

use super::MainWindow;
use super::preview::previewable;

/// How far ← and → on the scrubber move, and how far from the end End goes.
const SEEK_STEP: Duration = Duration::from_secs(5);

/// Tab and Shift+Tab move between the list and the deck.
pub fn bind_keys(cx: &mut App) {
    let window = Some("MainWindow");
    cx.bind_keys([
        KeyBinding::new("tab", FocusNextControl, window),
        KeyBinding::new("shift-tab", FocusPreviousControl, window),
    ]);
}

/// What the deck shows.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DeckState {
    look: PreviewLook,
    /// Nothing can be previewed: the text says why.
    disabled: bool,
    text: String,
    /// The text is why the last preview couldn't start or stopped.
    failed: bool,
    elapsed: String,
    total: String,
    /// How far through the preview is, 0 to 1.
    fill: f32,
}

/// A readout: minutes and seconds, rounded down.
fn mm_ss(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl MainWindow {
    /// What the deck shows now: the preview playing or paused, else why
    /// nothing can be previewed, else the last failure, else how to start.
    pub(super) fn deck_state(&self) -> DeckState {
        let idle = |text: &str, disabled: bool, failed: bool| DeckState {
            look: PreviewLook::Rest,
            disabled,
            text: text.to_owned(),
            failed,
            elapsed: "00:00".to_owned(),
            total: "--:--".to_owned(),
            fill: 0.,
        };
        let tracks = self.project.tracks();
        if let Some(previewing) = &self.previewing
            && let Some(track) = tracks.iter().find(|t| t.id() == previewing.track)
        {
            let preview = previewing.preview.as_ref();
            let (look, state) = match preview.state() {
                PreviewState::Playing => (PreviewLook::Playing, "Previewing"),
                PreviewState::Paused => (PreviewLook::Paused, "Paused"),
                // Ended or failed, until the next check notices.
                PreviewState::Ended | PreviewState::Failed(_) => (PreviewLook::Rest, "Previewing"),
            };
            if look != PreviewLook::Rest {
                let name = match self.project.track_artist(track) {
                    Some(artist) => format!("{} — {artist}", track.title()),
                    None => track.title().to_owned(),
                };
                let (position, length) = (preview.position(), preview.length());
                return DeckState {
                    look,
                    disabled: false,
                    text: format!("{state} · {name}"),
                    failed: false,
                    elapsed: mm_ss(position),
                    total: mm_ss(length),
                    fill: if length.is_zero() {
                        0.
                    } else {
                        (position.as_secs_f64() / length.as_secs_f64()) as f32
                    },
                };
            }
        }
        if !tracks.iter().any(previewable) {
            let why = if tracks.is_empty() {
                "Add tracks to preview"
            } else {
                "No tracks to preview yet"
            };
            return idle(why, true, false);
        }
        match &self.preview_failure {
            Some(failure) => idle(failure, false, true),
            None => idle("Preview stopped · click ▶ on any track", false, false),
        }
    }

    /// The deck in the footer bar.
    pub(super) fn deck(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.deck_state();
        let label = match state.look {
            PreviewLook::Playing => "Pause preview",
            PreviewLook::Rest | PreviewLook::Paused => "Play preview",
        };
        let scrubber = Scrubber::new("deck-scrubber", "Preview position")
            .fill(state.fill)
            .value(state.elapsed.clone())
            .focus(&self.scrubber_focus)
            .on_seek(cx.listener(|this, seek: &Seek, _, cx| this.seek_preview(*seek, cx)));
        PreviewDeck::new("deck", label, state.text, scrubber)
            .look(state.look)
            .focus(&self.deck_focus)
            .disabled(state.disabled)
            .failed(state.failed)
            .readouts(state.elapsed, state.total)
            .on_toggle(cx.listener(|this, _: &ClickEvent, _, cx| this.press_deck(cx)))
    }

    /// The deck's button: pauses or resumes the preview, as its row's
    /// button would. Stopped, it previews the first selected Track that
    /// can be previewed, or else the first in the list.
    fn press_deck(&mut self, cx: &mut Context<Self>) {
        // A preview that has ended but isn't checked yet counts as gone.
        if let Some(id) = self.previewing.as_ref().map(|p| p.track)
            && self.preview_look(id) != PreviewLook::Rest
        {
            self.toggle_preview(id, cx);
            return;
        }
        let selected = self.selection();
        let tracks = self.project.tracks();
        let first = selected
            .iter()
            .find_map(|id| tracks.iter().find(|t| t.id() == *id && previewable(t)))
            .or_else(|| tracks.iter().find(|t| previewable(t)))
            .map(|t| t.id());
        if let Some(id) = first {
            self.toggle_preview(id, cx);
        }
    }

    /// The scrubber was clicked, dragged or keyed: the preview moves there,
    /// playing or paused as it was. ←/→ step 5 seconds; End goes 5 seconds
    /// from the end. Nothing while stopped.
    fn seek_preview(&mut self, seek: Seek, cx: &mut Context<Self>) {
        let Some(id) = self.previewing.as_ref().map(|p| p.track) else {
            return;
        };
        if self.preview_look(id) == PreviewLook::Rest {
            return;
        }
        let Some(previewing) = &self.previewing else {
            return;
        };
        let preview = previewing.preview.as_ref();
        let (position, length) = (preview.position(), preview.length());
        let to = match seek {
            Seek::To(fraction) => length.mul_f32(fraction.clamp(0., 1.)),
            Seek::Back => position.saturating_sub(SEEK_STEP),
            Seek::Forward => position + SEEK_STEP,
            Seek::Start => Duration::ZERO,
            Seek::End => length.saturating_sub(SEEK_STEP),
        };
        preview.seek(to);
        cx.notify();
    }

    /// Tab and Shift+Tab: the list, then the deck's button and scrubber.
    pub(super) fn deck_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(
            cx.listener(|this, _: &FocusNextControl, window, cx| this.cycle_focus(1, window, cx)),
        )
        .on_action(cx.listener(|this, _: &FocusPreviousControl, window, cx| {
            this.cycle_focus(-1, window, cx)
        }))
    }

    /// Whether the deck's button or scrubber has the keyboard.
    pub(super) fn deck_has_focus(&self, window: &Window) -> bool {
        self.deck_focus.is_focused(window) || self.scrubber_focus.is_focused(window)
    }

    fn cycle_focus(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let mut order = vec![self.focus.clone()];
        if !self.deck_state().disabled {
            order.push(self.deck_focus.clone());
        }
        order.push(self.scrubber_focus.clone());
        let len = order.len() as isize;
        let next = match order.iter().position(|h| h.is_focused(window)) {
            Some(ix) => (ix as isize + step).rem_euclid(len) as usize,
            None => 0,
        };
        window.focus(&order[next], cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use burnarr_project::{ReadError, ReadState};
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::super::preview::tests::{look, path, ready, three, tick, with_tracks};
    use super::super::test_support::{click, shown};
    use super::*;

    fn deck(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> DeckState {
        cx.run_until_parked();
        view.read_with(cx, |this, _| this.deck_state())
    }

    #[gpui::test]
    fn stopped_it_says_how_to_start(cx: &mut TestAppContext) {
        let (view, cx, _fake) = three(cx);
        let deck = deck(&view, cx);
        assert_eq!(deck.text, "Preview stopped · click ▶ on any track");
        assert_eq!(
            (deck.elapsed.as_str(), deck.total.as_str()),
            ("00:00", "--:--")
        );
        assert_eq!(deck.fill, 0.);
        assert!(!deck.disabled);
        assert!(shown(
            cx,
            "deck-text: Preview stopped · click ▶ on any track"
        ));
    }

    #[gpui::test]
    fn previewing_it_shows_the_track_and_its_readouts_move(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-1");
        fake.advance(Duration::from_millis(72_900));
        tick(cx);

        let deck = deck(&view, cx);
        assert_eq!(deck.look, PreviewLook::Playing);
        assert_eq!(deck.text, "Previewing · 2.wav");
        assert_eq!(
            (deck.elapsed.as_str(), deck.total.as_str()),
            ("01:12", "03:00")
        );
        assert!((deck.fill - 72.9 / 180.).abs() < 0.001);
        // Drawn, not only worked out: the window redraws as it plays.
        assert!(shown(cx, "deck-elapsed: 01:12"));
        fake.advance(Duration::from_secs(3));
        tick(cx);
        assert!(shown(cx, "deck-elapsed: 01:15"));
    }

    #[gpui::test]
    fn paused_it_holds_where_it_stopped(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        fake.advance(Duration::from_secs(30));
        click(cx, "preview-0");
        fake.advance(Duration::from_secs(30));
        tick(cx);

        let deck = deck(&view, cx);
        assert_eq!(deck.look, PreviewLook::Paused);
        assert_eq!(deck.text, "Paused · 1.wav");
        assert_eq!(
            (deck.elapsed.as_str(), deck.total.as_str()),
            ("00:30", "03:00")
        );
    }

    #[gpui::test]
    fn the_text_names_the_artist_and_follows_edits(cx: &mut TestAppContext) {
        let (view, cx, _fake) = three(cx);
        click(cx, "preview-2");
        view.update(cx, |this, cx| {
            this.project
                .set_album_artist(burnarr_project::Artist::parse("The Late Shift").unwrap());
            let id = this.order()[2];
            this.project.set_track_title(
                id,
                burnarr_project::TrackTitle::parse("Neon Highway").unwrap(),
            );
            cx.notify();
        });
        assert_eq!(
            deck(&view, cx).text,
            "Previewing · Neon Highway — The Late Shift"
        );
        assert!(shown(
            cx,
            "deck-text: Previewing · Neon Highway — The Late Shift"
        ));
    }

    #[gpui::test]
    fn a_failure_shows_in_the_deck_until_the_next_preview_starts(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-1");
        fake.advance(Duration::from_secs(40));
        fake.fail(burnarr_preview::PreviewError::StoppedPartway);
        tick(cx);

        let failed = deck(&view, cx);
        assert_eq!(failed.look, PreviewLook::Rest);
        assert!(failed.failed);
        assert!(!failed.disabled);
        assert_eq!(failed.text, "Can't preview · 2.wav stopped partway through");
        assert_eq!(
            (failed.elapsed.as_str(), failed.total.as_str()),
            ("00:00", "--:--")
        );
        assert!(!shown(cx, "preview-alert"), "no alert any more");

        // Selecting and moving don't clear it.
        cx.simulate_keystrokes("end alt-up");
        assert!(deck(&view, cx).failed);

        click(cx, "preview-0");
        let playing = deck(&view, cx);
        assert!(!playing.failed);
        assert_eq!(playing.text, "Previewing · 1.wav");
    }

    #[gpui::test]
    fn play_starts_the_first_selected_track_that_can_preview(cx: &mut TestAppContext) {
        let (_view, cx, fake) = with_tracks(
            cx,
            vec![
                ready(180, 2),
                ReadState::Reading,
                ready(180, 2),
                ready(180, 2),
            ],
        );
        // Rows 2 to 4 selected; row 2 is still being read.
        cx.simulate_keystrokes(
            "home shift-down shift-down shift-down ctrl-up ctrl-up ctrl-up ctrl-space",
        );
        click(cx, "deck-play");
        assert_eq!(fake.sounding(), [path(3)]);
    }

    #[gpui::test]
    fn with_nothing_selected_play_starts_the_first_track_that_can_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) =
            with_tracks(cx, vec![ReadState::Reading, ready(180, 2), ready(180, 2)]);
        view.update(cx, |this, cx| {
            this.selection.set(Vec::new());
            cx.notify();
        });
        click(cx, "deck-play");
        assert_eq!(fake.sounding(), [path(2)]);
    }

    #[gpui::test]
    fn the_deck_and_the_rows_pause_and_resume_the_same_preview(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-2");
        click(cx, "deck-play");
        assert_eq!(fake.paused(), [path(3)]);
        assert_eq!(look(&view, cx, 2), PreviewLook::Paused);
        assert_eq!(deck(&view, cx).look, PreviewLook::Paused);

        click(cx, "preview-2");
        assert_eq!(deck(&view, cx).look, PreviewLook::Playing);
        click(cx, "deck-play");
        click(cx, "deck-play");
        assert_eq!(fake.sounding(), [path(3)]);
        assert_eq!(look(&view, cx, 2), PreviewLook::Playing);
        assert_eq!(fake.asked(), [path(3)], "resumed, never started again");
    }

    #[gpui::test]
    fn after_a_track_ends_play_follows_the_stopped_rule(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("home");
        click(cx, "preview-2");
        fake.advance(Duration::from_secs(180));
        tick(cx);
        assert_eq!(
            deck(&view, cx).text,
            "Preview stopped · click ▶ on any track"
        );
        click(cx, "deck-play");
        assert_eq!(fake.sounding(), [path(1)], "not the one that ended");
    }

    #[gpui::test]
    fn the_off_button_does_nothing(cx: &mut TestAppContext) {
        let (_view, cx, fake) = with_tracks(cx, vec![ReadState::Reading]);
        click(cx, "deck-play");
        assert!(fake.asked().is_empty());
    }

    /// The point `at` of the way along the scrubber.
    fn along(cx: &mut VisualTestContext, at: f32) -> gpui::Point<gpui::Pixels> {
        let bar = cx.debug_bounds("deck-scrubber").expect("the scrubber");
        gpui::point(bar.origin.x + bar.size.width * at, bar.center().y)
    }

    #[gpui::test]
    fn clicking_the_scrubber_jumps_and_keeps_previewing(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-0");
        let at = along(cx, 0.25);
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        let at = fake.position().unwrap().as_secs_f32();
        assert!((at - 45.).abs() < 1., "at {at}s");
        assert_eq!(fake.sounding(), [path(1)]);
        assert_eq!(deck(&view, cx).elapsed, mm_ss(fake.position().unwrap()));
    }

    #[gpui::test]
    fn dragging_the_scrubber_moves_live_and_pausing_survives_it(cx: &mut TestAppContext) {
        let (_view, cx, fake) = three(cx);
        click(cx, "preview-0");
        click(cx, "preview-0");
        let (start, middle, end) = (along(cx, 0.25), along(cx, 0.5), along(cx, 0.75));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(middle, MouseButton::Left, Modifiers::none());
        let at = fake.position().unwrap().as_secs_f32();
        assert!((at - 90.).abs() < 1., "live, at {at}s");
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        // Moving after letting go doesn't seek.
        cx.simulate_mouse_move(start, None, Modifiers::none());
        let at = fake.position().unwrap().as_secs_f32();
        assert!((at - 135.).abs() < 1., "at {at}s");
        assert_eq!(fake.paused(), [path(1)], "still paused");
    }

    #[gpui::test]
    fn the_keys_seek_while_the_scrubber_has_focus(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        click(cx, "preview-1");
        fake.advance(Duration::from_secs(60));
        // Tab goes from the list to the deck's button, then the scrubber.
        cx.simulate_keystrokes("tab");
        assert!(focused(&view, cx, |this| &this.deck_focus));
        cx.simulate_keystrokes("tab");
        assert!(focused(&view, cx, |this| &this.scrubber_focus));

        cx.simulate_keystrokes("right");
        assert_eq!(fake.position(), Some(Duration::from_secs(65)));
        cx.simulate_keystrokes("left left");
        assert_eq!(fake.position(), Some(Duration::from_secs(55)));
        cx.simulate_keystrokes("end");
        assert_eq!(
            fake.position(),
            Some(Duration::from_secs(175)),
            "near the end"
        );
        cx.simulate_keystrokes("home");
        assert_eq!(fake.position(), Some(Duration::ZERO));
        assert_eq!(fake.sounding(), [path(2)]);
        assert_eq!(selected_rows(&view, cx), 3, "the keys never reach the list");
    }

    #[gpui::test]
    fn space_and_enter_press_the_focused_deck_button(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        cx.simulate_keystrokes("end tab");
        assert!(focused(&view, cx, |this| &this.deck_focus));
        press(cx, "space");
        assert_eq!(fake.sounding(), [path(3)], "the deck's, not the list's");
        press(cx, "enter");
        assert_eq!(fake.paused(), [path(3)]);
        assert!(!shown(cx, "track-details-dialog"));
        cx.simulate_keystrokes("shift-tab");
        assert!(focused(&view, cx, |this| &this.focus));
        cx.simulate_keystrokes("home space");
        assert_eq!(
            fake.sounding(),
            [path(1)],
            "back on the list, Space is the row's"
        );
    }

    /// Checks the footer's order, left to right, and that the deck's title
    /// cuts off before the scrubber gets narrower than 120px.
    fn check_footer(cx: &mut VisualTestContext, burn_reason: bool) {
        cx.run_until_parked();
        let bounds = |cx: &mut VisualTestContext, name: &'static str| {
            cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"))
        };
        let play = bounds(cx, "deck-play");
        let scrubber = bounds(cx, "deck-scrubber");
        let meter = bounds(cx, "capacity-label");
        let burn = bounds(cx, "burn");
        assert!(scrubber.size.width >= gpui::px(120.), "{scrubber:?}");
        assert!(play.right() < scrubber.left());
        assert!(scrubber.right() < meter.left(), "{scrubber:?} {meter:?}");
        if burn_reason {
            let reason = bounds(cx, "burn-reason");
            assert!(meter.right() < reason.left(), "{meter:?} {reason:?}");
            assert!(reason.right() < burn.left());
        } else {
            assert!(meter.right() < burn.left());
        }
        let window = cx.update(|window, _| window.viewport_size());
        assert!(burn.right() <= window.width, "{burn:?} in {window:?}");
        // All on one line.
        assert!((play.center().y - burn.center().y).abs() < gpui::px(4.));
    }

    #[gpui::test]
    fn at_the_narrowest_window_the_footer_keeps_one_line(cx: &mut TestAppContext) {
        let (view, cx, _fake) = three(cx);
        view.update(cx, |this, cx| {
            this.project.set_album_title(
                burnarr_project::AlbumTitle::parse("A long album title for the deck").unwrap(),
            );
            let id = this.order()[0];
            this.project.set_track_title(
                id,
                burnarr_project::TrackTitle::parse(
                    "An extremely long track title that will never fit in the deck",
                )
                .unwrap(),
            );
            cx.notify();
        });
        click(cx, "preview-0");
        cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(700.)));
        check_footer(cx, false);
        cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
        check_footer(cx, false);
    }

    #[gpui::test]
    fn at_the_narrowest_window_burns_reason_still_fits(cx: &mut TestAppContext) {
        let (_view, cx, _fake) = with_tracks(cx, vec![ready(180, 2), ReadState::Reading]);
        cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(700.)));
        check_footer(cx, true);
    }

    #[gpui::test]
    fn the_scrubber_does_nothing_while_stopped(cx: &mut TestAppContext) {
        let (view, cx, fake) = three(cx);
        let at = along(cx, 0.5);
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        assert!(fake.asked().is_empty());
        assert_eq!(deck(&view, cx).elapsed, "00:00");
    }

    /// A key down and up: a focused control clicks on the key's release.
    fn press(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    }

    fn focused(
        view: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        handle: impl Fn(&MainWindow) -> &gpui::FocusHandle,
    ) -> bool {
        let handle = view.read_with(cx, |this, _| handle(this).clone());
        cx.update(|window, _| handle.is_focused(window))
    }

    fn selected_rows(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |this, _| this.selection().len())
    }

    #[gpui::test]
    fn with_no_tracks_its_button_is_off_and_says_why(cx: &mut TestAppContext) {
        let (view, cx, _fake) = with_tracks(cx, Vec::new());
        let deck = deck(&view, cx);
        assert!(deck.disabled);
        assert_eq!(deck.text, "Add tracks to preview");
        assert!(shown(cx, "deck-text: Add tracks to preview"));
    }

    #[gpui::test]
    fn with_no_track_ready_its_button_is_off_and_says_why(cx: &mut TestAppContext) {
        let (view, cx, _fake) = with_tracks(
            cx,
            vec![
                ReadState::Reading,
                ReadState::Error(ReadError::Missing),
                ReadState::Error(ReadError::Unreadable),
            ],
        );
        let deck = deck(&view, cx);
        assert!(deck.disabled);
        assert_eq!(deck.text, "No tracks to preview yet");
        assert_eq!(
            (deck.elapsed.as_str(), deck.total.as_str()),
            ("00:00", "--:--")
        );
    }
}
