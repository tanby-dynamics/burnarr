//! File › Project properties…: the project's Album title and Gap mode,
//! changed on Apply.

use burnarr_project::{AlbumTitle, AlbumTitleError, GapMode};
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
    album_title: Entity<TextInput>,
    /// Field errors show once the user has left the field or tried to
    /// apply, never while they're typing for the first time.
    show_errors: bool,
    /// The Gap mode chosen so far, set on the project only on Apply.
    gap_mode: GapMode,
    /// One per Gap mode card: Gapless, then 2-second gaps.
    gap_focus: [FocusHandle; 2],
    cancel_focus: FocusHandle,
    apply_focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl PropertiesDialog {
    pub fn new(
        properties: &ProjectProperties,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = properties
            .album_title
            .as_ref()
            .map_or("", AlbumTitle::as_str)
            .to_owned();
        let album_title = cx.new(|cx| {
            TextInput::new(text, cx)
                .aria_label("Album title")
                .selector("properties-album-title")
        });
        let changed = cx.subscribe(&album_title, |this, _, _: &TextInputEvent, cx| {
            this.refresh(cx)
        });
        // GPUI says focus moved while drawing a frame, too late to redraw
        // that one, so the error shows from the next.
        let left = cx.on_blur(&album_title.focus_handle(cx), window, |_, window, cx| {
            cx.defer_in(window, |this, _, cx| {
                this.show_errors = true;
                this.refresh(cx);
            });
        });
        Self {
            album_title,
            show_errors: false,
            gap_mode: properties.gap_mode,
            gap_focus: [cx.focus_handle(), cx.focus_handle()],
            cancel_focus: cx.focus_handle(),
            apply_focus: cx.focus_handle(),
            _subscriptions: [changed, left],
        }
    }

    /// The Album title as typed, or why it can't be one.
    fn parsed_title(&self, cx: &gpui::App) -> Result<Option<AlbumTitle>, AlbumTitleError> {
        AlbumTitle::parse(self.album_title.read(cx).text())
    }

    /// The Album title's field error, while it shows.
    fn title_error(&self, cx: &gpui::App) -> Option<AlbumTitleError> {
        self.show_errors
            .then(|| self.parsed_title(cx).err())
            .flatten()
    }

    /// Redraws the field and its error after the text or `show_errors`
    /// changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let invalid = self.title_error(cx).is_some();
        self.album_title
            .update(cx, |input, cx| input.set_invalid(invalid, cx));
        cx.notify();
    }

    /// Apply and Enter: applies, unless a field is in error, which then
    /// shows.
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.show_errors = true;
        match self.parsed_title(cx) {
            Ok(album_title) => cx.emit(PropertiesEvent::Apply(ProjectProperties {
                album_title,
                gap_mode: self.gap_mode,
            })),
            Err(_) => self.refresh(cx),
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
        self.album_title.focus_handle(cx)
    }
}

impl Render for PropertiesDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.title_error(cx).map(|error| error.to_string());
        let apply_off = error.is_some();
        let album_title = Field::new("Album title", self.album_title.clone())
            .error(error)
            .error_selector("properties-album-title-error");
        let mut focus_order = vec![
            self.focus_handle(cx),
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
