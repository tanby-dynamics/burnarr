//! File › Project properties…: the project's Album title, Album artist and
//! Gap mode, changed on Apply.

use burnarr_project::{AlbumTitle, Artist, GapMode, TypedTextError};
use burnarr_ui::{
    Choice, Dialog, TrackedText,
    tokens::{color, typography},
};
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window,
    div, prelude::*, px,
};

use crate::edit_dialog::{ApplyFooter, EditDialog, TextField};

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
    footer: ApplyFooter,
}

impl PropertiesDialog {
    pub fn new(
        properties: &ProjectProperties,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = properties.album_title.as_ref().map(AlbumTitle::as_str);
        let artist = properties.album_artist.as_ref().map(Artist::as_str);
        Self {
            album_title: TextField::new(
                title.unwrap_or_default(),
                "Album title",
                "properties-album-title",
                |this: &mut Self| &mut this.album_title,
                window,
                cx,
            ),
            album_artist: TextField::new(
                artist.unwrap_or_default(),
                "Album artist",
                "properties-album-artist",
                |this: &mut Self| &mut this.album_artist,
                window,
                cx,
            ),
            gap_mode: properties.gap_mode,
            gap_focus: [cx.focus_handle(), cx.focus_handle()],
            footer: ApplyFooter::new("properties", cx),
        }
    }

    /// The Album title as typed, or why it can't be one.
    fn parsed_title(&self, cx: &App) -> Result<Option<AlbumTitle>, TypedTextError> {
        AlbumTitle::parse(self.album_title.text(cx))
    }

    /// The Album artist as typed, or why it can't be one.
    fn parsed_artist(&self, cx: &App) -> Result<Option<Artist>, TypedTextError> {
        Artist::parse(self.album_artist.text(cx))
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

impl EditDialog for PropertiesDialog {
    fn fields(&self, cx: &App) -> [(&TextField, Option<TypedTextError>); 2] {
        let (title, artist) = (&self.album_title, &self.album_artist);
        [
            (title, title.shown_error(self.parsed_title(cx))),
            (artist, artist.shown_error(self.parsed_artist(cx))),
        ]
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        self.album_title.show_error();
        self.album_artist.show_error();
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
}

impl EventEmitter<PropertiesEvent> for PropertiesDialog {}

impl Focusable for PropertiesDialog {
    /// The Album title takes the first focus.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.album_title.focus_handle(cx)
    }
}

impl Render for PropertiesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let [(title, title_error), (artist, artist_error)] = self.fields(cx);
        let apply_off = title_error.is_some() || artist_error.is_some();
        let focus_order = vec![
            title.focus_handle(cx),
            artist.focus_handle(cx),
            self.gap_focus(self.gap_mode).clone(),
        ];
        let dialog = Dialog::new("Project properties")
            .small()
            .title_selector("properties-title")
            .child(title.field(title_error))
            .child(artist.field(artist_error))
            .child(self.gap_mode_picker(cx));
        self.footer.modal(dialog, focus_order, apply_off, cx)
    }
}
