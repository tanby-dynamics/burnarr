//! Track details…: one track's title and artist, changed on Apply.

use burnarr_project::{Artist, Project, Track, TrackId, TrackTitle, TypedTextError};
use burnarr_ui::{Button, Dialog, Field, ModalOverlay, Submit, TextInput, TextInputEvent};
use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render,
    Subscription, Window, div, prelude::*,
};

/// What the dialog sets on the track: its typed title and artist.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackDetails {
    pub title: Option<TrackTitle>,
    pub artist: Option<Artist>,
}

/// What the Track details dialog asks of its owner, which closes it.
pub enum TrackDetailsEvent {
    /// Apply: set these on the track.
    Apply(TrackDetails),
    /// Cancel or Escape: nothing changes.
    Cancel,
}

/// Where a track's title and artist come from.
pub struct TrackTexts {
    title: FieldTexts,
    artist: FieldTexts,
}

impl TrackTexts {
    pub fn of(project: &Project, track: &Track) -> Self {
        let owned = |text: Option<&str>| text.map(str::to_owned);
        let _ = project;
        Self {
            title: FieldTexts {
                typed: owned(track.typed_title().map(TrackTitle::as_str)),
            },
            artist: FieldTexts {
                typed: owned(track.typed_artist().map(Artist::as_str)),
            },
        }
    }
}

/// Where one field's text comes from.
struct FieldTexts {
    /// What the user typed before.
    typed: Option<String>,
}

impl FieldTexts {
    /// What the field starts with.
    fn start(&self) -> String {
        self.typed.clone().unwrap_or_default()
    }

    /// What to store for the field's `text`, or why it can't be stored.
    fn to_store<T>(
        &self,
        text: &str,
        parse: fn(&str) -> Result<Option<T>, TypedTextError>,
    ) -> Result<Option<T>, TypedTextError> {
        parse(text)
    }
}

/// The Track details dialog: edits a copy of one track's title and artist,
/// which its owner sets on [`TrackDetailsEvent::Apply`]. Its owner puts it
/// beside the window's content, as with the Project properties dialog.
pub struct TrackDetailsDialog {
    track: TrackId,
    title: DetailField,
    artist: DetailField,
    cancel_focus: FocusHandle,
    apply_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// A field, and whether its error may show: once the user has left the field
/// or tried to apply, never while they're typing for the first time.
struct DetailField {
    texts: FieldTexts,
    input: Entity<TextInput>,
    show_error: bool,
}

impl DetailField {
    fn to_store<T>(
        &self,
        parse: fn(&str) -> Result<Option<T>, TypedTextError>,
        cx: &App,
    ) -> Result<Option<T>, TypedTextError> {
        self.texts.to_store(self.input.read(cx).text(), parse)
    }
}

impl TrackDetailsDialog {
    pub fn new(
        track: TrackId,
        texts: TrackTexts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let title = Self::field(
            texts.title,
            "Title",
            "track-details-title",
            |this| &mut this.title,
            &mut subscriptions,
            window,
            cx,
        );
        let artist = Self::field(
            texts.artist,
            "Artist",
            "track-details-artist",
            |this| &mut this.artist,
            &mut subscriptions,
            window,
            cx,
        );
        Self {
            track,
            title,
            artist,
            cancel_focus: cx.focus_handle(),
            apply_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// The track being edited.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// A field on `texts`. Adds the subscriptions that keep its error up to
    /// date. `field` finds it in the dialog.
    fn field(
        texts: FieldTexts,
        label: &'static str,
        selector: &'static str,
        field: fn(&mut Self) -> &mut DetailField,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DetailField {
        let input = cx.new(|cx| {
            TextInput::new(texts.start(), cx)
                .aria_label(label)
                .selector(selector)
        });
        subscriptions
            .push(cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| this.refresh(cx)));
        // GPUI says focus moved while drawing a frame, too late to redraw
        // that one, so the error shows from the next.
        subscriptions.push(
            cx.on_blur(&input.focus_handle(cx), window, move |_, window, cx| {
                cx.defer_in(window, move |this, _, cx| {
                    field(this).show_error = true;
                    this.refresh(cx);
                });
            }),
        );
        DetailField {
            texts,
            input,
            show_error: false,
        }
    }

    /// The title's field error, while it shows.
    fn title_error(&self, cx: &App) -> Option<TypedTextError> {
        let error = self.title.to_store(TrackTitle::parse, cx).err();
        error.filter(|_| self.title.show_error)
    }

    /// The artist's field error, while it shows.
    fn artist_error(&self, cx: &App) -> Option<TypedTextError> {
        let error = self.artist.to_store(Artist::parse, cx).err();
        error.filter(|_| self.artist.show_error)
    }

    /// Redraws the fields and their errors after a text or `show_error`
    /// changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        for (field, error) in [
            (&self.title, self.title_error(cx)),
            (&self.artist, self.artist_error(cx)),
        ] {
            field
                .input
                .update(cx, |input, cx| input.set_invalid(error.is_some(), cx));
        }
        cx.notify();
    }

    /// Apply and Enter: applies, unless a field is in error, which then
    /// shows.
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.title.show_error = true;
        self.artist.show_error = true;
        match (
            self.title.to_store(TrackTitle::parse, cx),
            self.artist.to_store(Artist::parse, cx),
        ) {
            (Ok(title), Ok(artist)) => {
                cx.emit(TrackDetailsEvent::Apply(TrackDetails { title, artist }))
            }
            _ => self.refresh(cx),
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(TrackDetailsEvent::Cancel);
    }
}

impl EventEmitter<TrackDetailsEvent> for TrackDetailsDialog {}

impl Focusable for TrackDetailsDialog {
    /// The title takes the first focus.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.title.input.focus_handle(cx)
    }
}

impl Render for TrackDetailsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title_error = self.title_error(cx).map(|error| error.to_string());
        let artist_error = self.artist_error(cx).map(|error| error.to_string());
        let apply_off = title_error.is_some() || artist_error.is_some();
        let title = Field::new("Title", self.title.input.clone())
            .error(title_error)
            .error_selector("track-details-title-error");
        let artist = Field::new("Artist", self.artist.input.clone())
            .error(artist_error)
            .error_selector("track-details-artist-error");
        let mut focus_order = vec![
            self.focus_handle(cx),
            self.artist.input.focus_handle(cx),
            self.cancel_focus.clone(),
        ];
        if !apply_off {
            focus_order.push(self.apply_focus.clone());
        }
        let dialog = Dialog::new("Track details")
            .small()
            .child(title)
            .child(artist)
            .action(
                div()
                    .debug_selector(|| "track-details-cancel".into())
                    .child(
                        Button::secondary("track-details-cancel", "Cancel")
                            .focus(&self.cancel_focus)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.cancel(cx);
                                cx.stop_propagation();
                            })),
                    ),
            )
            .action(
                div().debug_selector(|| "track-details-apply".into()).child(
                    div()
                        .when(apply_off, |el| {
                            el.debug_selector(|| "track-details-apply-off".into())
                        })
                        .child(
                            Button::primary("track-details-apply", "Apply")
                                .focus(&self.apply_focus)
                                .disabled(apply_off)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.apply(cx);
                                    cx.stop_propagation();
                                })),
                        ),
                ),
            );
        let view = cx.entity().downgrade();
        div()
            .debug_selector(|| "track-details-dialog".into())
            .absolute()
            .inset_0()
            // Enter in a field.
            .on_action(cx.listener(|this, _: &Submit, _, cx| this.apply(cx)))
            .child(
                ModalOverlay::new("track-details")
                    .focus_order(focus_order)
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.cancel(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}
