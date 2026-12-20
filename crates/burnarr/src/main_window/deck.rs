//! The preview deck at the left of the footer bar: what is previewing, its
//! play/pause button and a scrubber to seek it. It controls the same
//! preview as the rows' buttons (see `preview.rs`).

use std::time::Duration;

use burnarr_preview::PreviewState;
use burnarr_ui::{PreviewDeck, PreviewLook, Scrubber, Seek};
use gpui::{ClickEvent, Context, IntoElement};

use super::MainWindow;
use super::preview::previewable;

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
            .on_seek(cx.listener(|this, seek: &Seek, _, cx| this.seek_preview(*seek, cx)));
        PreviewDeck::new("deck", label, state.text, scrubber)
            .look(state.look)
            .disabled(state.disabled)
            .failed(state.failed)
            .readouts(state.elapsed, state.total)
            .on_toggle(cx.listener(|this, _: &ClickEvent, _, cx| this.press_deck(cx)))
    }

    /// The deck's button.
    fn press_deck(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
    }

    /// The scrubber was clicked, dragged or keyed.
    fn seek_preview(&mut self, seek: Seek, cx: &mut Context<Self>) {
        let _ = (seek, cx);
    }
}

#[cfg(test)]
mod tests {
    use burnarr_project::{ReadError, ReadState};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::super::preview::tests::{three, tick, with_tracks};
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
