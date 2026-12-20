use gpui::{
    App, BoxShadow, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px, svg,
};

use crate::button::{focus_ring, shows_ring};
use crate::tokens::{color, font, glow, radius, space, typography};
use crate::{Icon, PreviewLook, Scrubber, TrackedText, TypeStyle};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.deck`: what is previewing, a 48px play/pause button and a
/// [`Scrubber`] between the elapsed and total readouts. See "Preview deck"
/// in `docs/design/components.md`.
///
/// Debug selectors, for an `id` of `deck`: `deck-play` on the button,
/// `deck-text: <text>` on the line of text, `deck-elapsed: <readout>` and
/// `deck-total: <readout>` on the readouts.
#[derive(IntoElement)]
pub struct PreviewDeck {
    id: SharedString,
    look: PreviewLook,
    label: SharedString,
    text: SharedString,
    failed: bool,
    disabled: bool,
    elapsed: SharedString,
    total: SharedString,
    scrubber: Scrubber,
    focus: Option<FocusHandle>,
    on_toggle: Option<ClickHandler>,
}

impl PreviewDeck {
    /// `label` names the button ("Pause preview"); `text` says what's
    /// previewing ("Previewing · Neon Highway — The Late Shift").
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: impl Into<SharedString>,
        scrubber: Scrubber,
    ) -> Self {
        Self {
            id: id.into(),
            look: PreviewLook::Rest,
            label: label.into(),
            text: text.into(),
            failed: false,
            disabled: false,
            elapsed: "00:00".into(),
            total: "--:--".into(),
            scrubber,
            focus: None,
            on_toggle: None,
        }
    }

    /// `Playing` shows ❚❚ with the magenta glow; `Rest` and `Paused` show ▶.
    pub fn look(mut self, look: PreviewLook) -> Self {
        self.look = look;
        self
    }

    /// The text is a failure: `neon-error`.
    pub fn failed(mut self, failed: bool) -> Self {
        self.failed = failed;
        self
    }

    /// The button is off. The text is the written reason, and describes it.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The elapsed and total readouts, as `mm:ss`.
    pub fn readouts(
        mut self,
        elapsed: impl Into<SharedString>,
        total: impl Into<SharedString>,
    ) -> Self {
        self.elapsed = elapsed.into();
        self.total = total.into();
        self
    }

    /// Makes the button take keyboard focus through `handle`: Enter and
    /// Space press it.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// The button was pressed.
    pub fn on_toggle(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }
}

/// The deck's line of text: Chakra Petch 600 at 14px.
const DECK_TEXT: TypeStyle = TypeStyle {
    family: font::UI,
    size: px(14.),
    line_height: 1.3,
    weight: FontWeight(600.),
    uppercase: false,
    letter_spacing_em: 0.,
};

impl RenderOnce for PreviewDeck {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let enabled = !self.disabled;
        let focus = self.focus.filter(|_| enabled);
        let on_toggle = self.on_toggle.filter(|_| enabled);
        let ring_shows = shows_ring(focus.as_ref(), window);
        let playing = self.look == PreviewLook::Playing;
        let previewing = self.look != PreviewLook::Rest;
        let tint = if enabled {
            color::NEON_PLAY
        } else {
            color::DENIM_500
        };
        let button_selector = format!("{id}-play");
        let button = div()
            .id(ElementId::Name(button_selector.clone().into()))
            .debug_selector(move || button_selector)
            .role(Role::Button)
            .aria_label(self.label)
            .when(!enabled, |el| el.aria_description(self.text.clone()))
            .when_some(focus, |el, handle| el.track_focus(&handle))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(48.))
            .rounded(radius::PILL)
            .border_2()
            .border_color(tint)
            .when(!enabled, |el| el.border_dashed())
            .when(enabled, |el| el.cursor_pointer())
            .when(playing, |el| {
                el.shadow(vec![BoxShadow {
                    color: gpui::Rgba {
                        a: 0.6,
                        ..color::NEON_PLAY
                    }
                    .into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: glow::HOT_BLUR,
                    spread_radius: px(0.),
                    inset: false,
                }])
            })
            .child(
                svg()
                    .path(if playing { Icon::Pause } else { Icon::Play }.path())
                    .size(px(18.))
                    .text_color(if enabled {
                        color::NEON_PLAY
                    } else {
                        color::TEXT_DIM
                    }),
            )
            .when(ring_shows, |el| el.child(focus_ring(radius::PILL)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(on_toggle, |el, handler| el.on_click(handler));
        let text = self.text.clone();
        let text_selector = format!("{id}-text: {text}");
        let line = DECK_TEXT
            .apply(div())
            .debug_selector(move || text_selector)
            // Adds nothing to the deck's narrowest width, so the title is
            // what cuts off: as wide as the column, never wider.
            .w_0()
            .min_w_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_color(if self.failed {
                color::NEON_ERROR
            } else {
                color::TEXT_PRIMARY
            })
            .child(text);
        let readout = |name: &str, value: SharedString, tint| {
            let selector = format!("{id}-{name}: {value}");
            div()
                .debug_selector(move || selector)
                .flex_none()
                .child(TrackedText::new(value, typography::READOUT).color(tint))
        };
        let (elapsed_tint, total_tint) = if previewing {
            (color::NEON_PLAY, color::TEXT_MUTED)
        } else {
            (color::TEXT_MUTED, color::TEXT_MUTED)
        };
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .min_w_0()
            .child(button)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(line)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S3)
                            .child(readout("elapsed", self.elapsed, elapsed_tint))
                            .child(self.scrubber)
                            .child(readout("total", self.total, total_tint)),
                    ),
            )
    }
}
