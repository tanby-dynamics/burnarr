//! Track details…: one track's title and artist, changed on Apply.

use burnarr_project::{AdaptedText, Artist, Project, Track, TrackId, TrackTitle, TypedTextError};
use burnarr_ui::{Dialog, one_line};
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, prelude::*,
};

use crate::edit_dialog::{ApplyFooter, EditDialog, TextField};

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
    track: TrackId,
    cd_text: CdTextRule,
    title: FieldTexts,
    artist: FieldTexts,
}

impl TrackTexts {
    pub fn of(project: &Project, track: &Track) -> Self {
        let owned = |text: Option<&str>| text.map(str::to_owned);
        let album_artist = project.album_artist().map(Artist::as_str);
        Self {
            track: track.id(),
            cd_text: CdTextRule {
                with_own_text: project.has_cd_text_if(track.id(), true),
                without: project.has_cd_text_if(track.id(), false),
            },
            title: FieldTexts {
                kind: "title",
                typed: owned(track.typed_title().map(TrackTitle::as_str)),
                tag: owned(track.tag_title()),
                fallback: Some(Fallback {
                    reads: track.file_name().to_owned(),
                    burned: track.file_name_on_disc().to_owned(),
                }),
            },
            artist: FieldTexts {
                kind: "artist",
                typed: owned(track.typed_artist().map(Artist::as_str)),
                tag: owned(track.tag_artist()),
                fallback: album_artist.map(|artist| Fallback {
                    reads: artist.to_owned(),
                    burned: artist.to_owned(),
                }),
            },
        }
    }
}

/// Whether the project has CD-Text to write, which may be up to the text in
/// the dialog's fields.
#[derive(Clone, Copy)]
struct CdTextRule {
    /// When the track has a title or artist of its own.
    with_own_text: bool,
    /// When it has neither.
    without: bool,
}

/// Where one field's text comes from.
struct FieldTexts {
    /// What the field is for, in its hint.
    kind: &'static str,
    /// What the user typed before.
    typed: Option<String>,
    /// The file's tag.
    tag: Option<String>,
    /// What stands in when there is neither.
    fallback: Option<Fallback>,
}

/// The text that stands in for a title or artist the track doesn't have.
struct Fallback {
    /// As the list shows it: for a title, the file's name.
    reads: String,
    /// As it goes to CD-Text: for a title, the file's name on the disc.
    burned: String,
}

impl FieldTexts {
    /// What the field starts with.
    fn start(&self) -> &str {
        self.typed.as_ref().or(self.tag.as_ref()).map_or("", |t| t)
    }

    /// What an empty field falls back to, if anything.
    fn placeholder(&self) -> &str {
        let fallback = self.fallback.as_ref().map(|fallback| &fallback.reads);
        self.tag.as_ref().or(fallback).map_or("", |t| t)
    }

    /// Whether the field's `text` is the tag as the field shows it.
    fn is_tag(&self, text: &str) -> bool {
        self.tag
            .as_ref()
            .is_some_and(|tag| one_line(tag) == text.trim())
    }

    /// What to store for the field's `text`, or why it can't be stored. The
    /// tag's own text isn't stored, so it's never an error, unless the user
    /// typed it before the file had that tag: then it stays stored until
    /// they change it.
    fn to_store<T>(
        &self,
        text: &str,
        parse: fn(&str) -> Result<Option<T>, TypedTextError>,
    ) -> Result<Option<T>, TypedTextError> {
        let unchanged = self.typed.as_deref() == Some(text.trim());
        if self.is_tag(text) && !unchanged {
            return Ok(None);
        }
        parse(text)
    }

    /// Whether the field's `text` gives the track a title or artist of its
    /// own: typed, or the tag an empty field goes back to.
    fn is_own(&self, text: &str) -> bool {
        !text.trim().is_empty() || self.tag.is_some()
    }

    /// The field's `text` as adapted for CD-Text, if that differs from how it
    /// reads. Typed text never does: it needs no adapting, or is in error.
    /// Shortening to fit the whole disc isn't counted: the Burn dialog's
    /// note covers that.
    fn adapted(&self, text: &str) -> Option<AdaptedText> {
        let (reads, burned) = match (&self.tag, &self.fallback) {
            (Some(tag), _) if text.trim().is_empty() || self.is_tag(text) => (tag, tag),
            (None, Some(fallback)) if text.trim().is_empty() => (&fallback.reads, &fallback.burned),
            _ => return None,
        };
        Some(AdaptedText::adapt(burned)).filter(|adapted| adapted.as_str() != reads)
    }
}

/// The Track details dialog: edits a copy of one track's title and artist,
/// which its owner sets on [`TrackDetailsEvent::Apply`]. Its owner puts it
/// beside the window's content, as with the Project properties dialog.
pub struct TrackDetailsDialog {
    track: TrackId,
    cd_text: CdTextRule,
    title: DetailField,
    artist: DetailField,
    footer: ApplyFooter,
}

/// A field, and where its text comes from.
struct DetailField {
    texts: FieldTexts,
    field: TextField,
}

impl DetailField {
    fn to_store<T>(
        &self,
        parse: fn(&str) -> Result<Option<T>, TypedTextError>,
        cx: &App,
    ) -> Result<Option<T>, TypedTextError> {
        self.texts.to_store(self.field.text(cx), parse)
    }

    /// What will be written to the disc, when adapting makes that differ
    /// from the text.
    fn hint(&self, cx: &App) -> Option<String> {
        let adapted = self.texts.adapted(self.field.text(cx))?;
        Some(if adapted.is_blank() {
            format!(
                "CD-Text can't hold this {}, so it will be blank",
                self.texts.kind
            )
        } else {
            format!("CD-Text will read “{}”", adapted.as_str())
        })
    }

    /// Falls back to `texts` from now on. The field's text stays as it is.
    fn set_texts(&mut self, texts: FieldTexts, cx: &mut App) {
        self.field.set_placeholder(texts.placeholder(), cx);
        self.texts = texts;
    }
}

impl TrackDetailsDialog {
    pub fn new(texts: TrackTexts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            track: texts.track,
            cd_text: texts.cd_text,
            title: Self::detail_field(
                texts.title,
                "Title",
                "track-details-title",
                |this| &mut this.title.field,
                window,
                cx,
            ),
            artist: Self::detail_field(
                texts.artist,
                "Artist",
                "track-details-artist",
                |this| &mut this.artist.field,
                window,
                cx,
            ),
            footer: ApplyFooter::new("track-details", cx),
        }
    }

    /// A field on `texts`; the rest as [`TextField::new`] takes it.
    fn detail_field(
        texts: FieldTexts,
        label: &'static str,
        selector: &'static str,
        find: fn(&mut Self) -> &mut TextField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DetailField {
        let field = TextField::new(texts.start(), label, selector, find, window, cx);
        field.set_placeholder(texts.placeholder(), cx);
        DetailField { texts, field }
    }

    /// The track being edited.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// A file was read again: what the fields fall back to, or whether the
    /// project has CD-Text, may have changed. The fields' text stays as it
    /// is.
    pub fn set_texts(&mut self, texts: TrackTexts, cx: &mut Context<Self>) {
        self.cd_text = texts.cd_text;
        self.title.set_texts(texts.title, cx);
        self.artist.set_texts(texts.artist, cx);
        self.refresh(cx);
    }

    /// Whether the project would have CD-Text to write with the text now in
    /// the fields. Without, the hints have nothing to say.
    fn has_cd_text(&self, cx: &App) -> bool {
        let own_text = [&self.title, &self.artist]
            .into_iter()
            .any(|detail| detail.texts.is_own(detail.field.text(cx)));
        if own_text {
            self.cd_text.with_own_text
        } else {
            self.cd_text.without
        }
    }
}

impl EditDialog for TrackDetailsDialog {
    fn fields(&self, cx: &App) -> [(&TextField, Option<TypedTextError>); 2] {
        let (title, artist) = (&self.title, &self.artist);
        [
            (
                &title.field,
                title
                    .field
                    .shown_error(title.to_store(TrackTitle::parse, cx)),
            ),
            (
                &artist.field,
                artist.field.shown_error(artist.to_store(Artist::parse, cx)),
            ),
        ]
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        self.title.field.show_error();
        self.artist.field.show_error();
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
        self.title.field.focus_handle(cx)
    }
}

impl Render for TrackDetailsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let [(title, title_error), (artist, artist_error)] = self.fields(cx);
        let apply_off = title_error.is_some() || artist_error.is_some();
        let has_cd_text = self.has_cd_text(cx);
        let hint = |detail: &DetailField| detail.hint(cx).filter(|_| has_cd_text);
        let dialog = Dialog::new("Track details")
            .small()
            .child(title.field(title_error).hint(hint(&self.title)))
            .child(artist.field(artist_error).hint(hint(&self.artist)));
        let focus_order = vec![title.focus_handle(cx), artist.focus_handle(cx)];
        self.footer.modal(dialog, focus_order, apply_off, cx)
    }
}
