//! File › Project properties…: the project's Album title, Album artist and
//! Gap mode, changed on Apply.

use burnarr_project::{AlbumTitle, Artist, GapMode, TypedTextError};
use burnarr_ui::{
    Button, Choice, Dialog, Field, ModalOverlay, Submit, TextInput, TextInputEvent, TrackedText,
    tokens::{color, typography},
};
use gpui::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render,
    Subscription, Window, div, prelude::*, px,
};

/// What the dialog sets on the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectProperties {
    pub album_title: Option<AlbumTitle>,
    pub album_artist: Option<Artist>,
    pub gap_mode: GapMode,
}

/// What the Project properties dialog asks of its owner, which closes it.
pub enum PropertiesEvent {
    /// Apply: set these on the project.
    Apply(ProjectProperties),
    /// Cancel or Escape: nothing changes.
    Cancel,
}

/// The Project properties dialog: edits a copy of the project's properties,
/// which its owner sets on [`PropertiesEvent::Apply`]. Its owner puts it
/// beside the window's content, as with the Settings dialog.
pub struct PropertiesDialog {
    album_title: TextField,
    album_artist: TextField,
    /// The Gap mode chosen so far, set on the project only on Apply.
    gap_mode: GapMode,
    /// One per Gap mode card: Gapless, then 2-second gaps.
    gap_focus: [FocusHandle; 2],
    cancel_focus: FocusHandle,
    apply_focus: FocusHandle,
    _subscriptions: [Subscription; 4],
}

/// A text field, and whether its error may show: once the user has left the
/// field or tried to apply, never while they're typing for the first time.
struct TextField {
    input: Entity<TextInput>,
    show_error: bool,
}

impl PropertiesDialog {
    pub fn new(
        properties: &ProjectProperties,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = properties.album_title.as_ref().map(AlbumTitle::as_str);
        let artist = properties.album_artist.as_ref().map(Artist::as_str);
        let (album_title, title_events) = Self::text_field(
            title,
            "Album title",
            "properties-album-title",
            |this| &mut this.album_title,
            window,
            cx,
        );
        let (album_artist, artist_events) = Self::text_field(
            artist,
            "Album artist",
            "properties-album-artist",
            |this| &mut this.album_artist,
            window,
            cx,
        );
        let ([title_changed, title_left], [artist_changed, artist_left]) =
            (title_events, artist_events);
        Self {
            album_title,
            album_artist,
            gap_mode: properties.gap_mode,
            gap_focus: [cx.focus_handle(), cx.focus_handle()],
            cancel_focus: cx.focus_handle(),
            apply_focus: cx.focus_handle(),
            _subscriptions: [title_changed, title_left, artist_changed, artist_left],
        }
    }

    /// A text field holding `text`, and the subscriptions that keep its error
    /// up to date. `field` finds it in the dialog.
    fn text_field(
        text: Option<&str>,
        label: &'static str,
        selector: &'static str,
        field: fn(&mut Self) -> &mut TextField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (TextField, [Subscription; 2]) {
        let text = text.unwrap_or_default().to_owned();
        let input = cx.new(|cx| {
            TextInput::new(text, cx)
                .aria_label(label)
                .selector(selector)
        });
        let changed = cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| this.refresh(cx));
        // GPUI says focus moved while drawing a frame, too late to redraw
        // that one, so the error shows from the next.
        let left = cx.on_blur(&input.focus_handle(cx), window, move |_, window, cx| {
            cx.defer_in(window, move |this, _, cx| {
                field(this).show_error = true;
                this.refresh(cx);
            });
        });
        let field = TextField {
            input,
            show_error: false,
        };
        (field, [changed, left])
    }

    /// The Album title as typed, or why it can't be one.
    fn parsed_title(&self, cx: &gpui::App) -> Result<Option<AlbumTitle>, TypedTextError> {
        AlbumTitle::parse(self.album_title.input.read(cx).text())
    }

    /// The Album artist as typed, or why it can't be one.
    fn parsed_artist(&self, cx: &gpui::App) -> Result<Option<Artist>, TypedTextError> {
        Artist::parse(self.album_artist.input.read(cx).text())
    }

    /// The Album title's field error, while it shows.
    fn title_error(&self, cx: &gpui::App) -> Option<TypedTextError> {
        let error = self.parsed_title(cx).err();
        error.filter(|_| self.album_title.show_error)
    }

    /// The Album artist's field error, while it shows.
    fn artist_error(&self, cx: &gpui::App) -> Option<TypedTextError> {
        let error = self.parsed_artist(cx).err();
        error.filter(|_| self.album_artist.show_error)
    }

    /// Redraws the fields and their errors after a text or `show_error`
    /// changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        for (field, error) in [
            (&self.album_title, self.title_error(cx)),
            (&self.album_artist, self.artist_error(cx)),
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
        self.album_title.show_error = true;
        self.album_artist.show_error = true;
        match (self.parsed_title(cx), self.parsed_artist(cx)) {
            (Ok(album_title), Ok(album_artist)) => {
                cx.emit(PropertiesEvent::Apply(ProjectProperties {
                    album_title,
                    album_artist,
                    gap_mode: self.gap_mode,
                }))
            }
            _ => self.refresh(cx),
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(PropertiesEvent::Cancel);
    }

    fn gap_focus(&self, mode: GapMode) -> &FocusHandle {
        &self.gap_focus[GAP_MODES
            .iter()
            .position(|card| card.mode == mode)
            .unwrap_or(0)]
    }

    /// The Gap mode as a radio group of choice cards: Tab reaches the
    /// chosen card, the arrows move the choice.
    fn gap_mode_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("properties-gap-mode")
            .role(gpui::Role::RadioGroup)
            .aria_label("Gap mode")
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let mode = match event.keystroke.key.as_str() {
                    "up" | "left" => GapMode::Gapless,
                    "down" | "right" => GapMode::TwoSeconds,
                    _ => return,
                };
                cx.stop_propagation();
                this.gap_mode = mode;
                window.focus(this.gap_focus(mode), cx);
                cx.notify();
            }))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(TrackedText::new("Gap mode", typography::LABEL).color(color::TEXT_MUTED))
            .children(GAP_MODES.iter().enumerate().map(
                |(ix, &GapModeCard { mode, id, detail })| {
                    let checked = self.gap_mode == mode;
                    div()
                        .when(checked, |el| {
                            el.debug_selector(move || format!("{id}-checked"))
                        })
                        .child(
                            Choice::without_key(id, mode.name(), checked)
                                .detail(detail)
                                .focus(&self.gap_focus[ix])
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.gap_mode = mode;
                                    cx.notify();
                                })),
                        )
                },
            ))
    }
}

/// A Gap mode card: named by its mode, with a line of detail.
struct GapModeCard {
    mode: GapMode,
    id: &'static str,
    detail: &'static str,
}

/// The Gap mode cards, in order.
const GAP_MODES: [GapModeCard; 2] = [
    GapModeCard {
        mode: GapMode::Gapless,
        id: "properties-gap-gapless",
        detail: "Each track runs straight into the next",
    },
    GapModeCard {
        mode: GapMode::TwoSeconds,
        id: "properties-gap-two-seconds",
        detail: "Two seconds of silence between tracks",
    },
];

impl EventEmitter<PropertiesEvent> for PropertiesDialog {}

impl Focusable for PropertiesDialog {
    /// The Album title takes the first focus.
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.album_title.input.focus_handle(cx)
    }
}

impl Render for PropertiesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title_error = self.title_error(cx).map(|error| error.to_string());
        let artist_error = self.artist_error(cx).map(|error| error.to_string());
        let apply_off = title_error.is_some() || artist_error.is_some();
        let album_title = Field::new("Album title", self.album_title.input.clone())
            .error(title_error)
            .error_selector("properties-album-title-error");
        let album_artist = Field::new("Album artist", self.album_artist.input.clone())
            .error(artist_error)
            .error_selector("properties-album-artist-error");
        let mut focus_order = vec![
            self.focus_handle(cx),
            self.album_artist.input.focus_handle(cx),
            self.gap_focus(self.gap_mode).clone(),
            self.cancel_focus.clone(),
        ];
        if !apply_off {
            focus_order.push(self.apply_focus.clone());
        }
        let dialog = Dialog::new("Project properties")
            .small()
            .title_selector("properties-title")
            .child(album_title)
            .child(album_artist)
            .child(self.gap_mode_picker(cx))
            .action(
                div().debug_selector(|| "properties-cancel".into()).child(
                    Button::secondary("properties-cancel", "Cancel")
                        .focus(&self.cancel_focus)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.cancel(cx);
                            cx.stop_propagation();
                        })),
                ),
            )
            .action(
                div().debug_selector(|| "properties-apply".into()).child(
                    div()
                        .when(apply_off, |el| {
                            el.debug_selector(|| "properties-apply-off".into())
                        })
                        .child(
                            Button::primary("properties-apply", "Apply")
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
            .debug_selector(|| "properties-dialog".into())
            .absolute()
            .inset_0()
            // Enter in a field.
            .on_action(cx.listener(|this, _: &Submit, _, cx| this.apply(cx)))
            .child(
                ModalOverlay::new("properties")
                    .focus_order(focus_order)
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.cancel(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}
