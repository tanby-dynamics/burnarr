use gpui::{
    App, BoxShadow, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, Rgba, SharedString, StatefulInteractiveElement, Styled,
    Window, div, linear_gradient, point, prelude::FluentBuilder, px, svg,
};

use crate::button::focus_ring;
use crate::focus_visible::shows_ring;
use crate::{
    Icon, TrackedText, TypeStyle,
    tokens::{color, font, radius, size, space},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The one orange control that starts a burn (`.burn-btn` in
/// `components.css`). See "The Burn button" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct BurnButton {
    id: ElementId,
    disabled_reason: Option<SharedString>,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl BurnButton {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            disabled_reason: None,
            focus: None,
            on_click: None,
        }
    }

    /// Disables the button: dashed brown border, no glow, clicks ignored.
    /// The reason becomes its accessible description; the caller also writes
    /// it beside the button (design rule 8).
    pub fn disabled_because(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        self.disabled_reason = reason.map(Into::into);
        self
    }

    /// Makes the button take keyboard focus through `handle` while it's
    /// enabled: Enter and Space press it, and the yellow focus ring shows
    /// when the keyboard put focus there.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

fn shadow(color: Rgba, blur: f32, inset: bool) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset,
    }
}

/// `.burn-btn`: Audiowide 26px, tracked .08em.
const LABEL: TypeStyle = TypeStyle {
    family: font::DISPLAY,
    size: px(26.),
    line_height: 1.,
    weight: FontWeight(400.),
    uppercase: true,
    letter_spacing_em: 0.08,
};

impl RenderOnce for BurnButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = self.disabled_reason.is_none();
        let focus = self.focus.filter(|_| enabled);
        let ring_shows = shows_ring(focus.as_ref(), window, cx);
        let selector = self.id.to_string();
        let inner_glow = Rgba {
            a: 0.45,
            ..color::NEON_BURN
        };
        let label = TrackedText::new("Burn", LABEL);
        let label = if enabled {
            label.color(color::BURN_TEXT).glow(
                Rgba {
                    a: 0.9,
                    ..color::NEON_BURN
                },
                px(10.),
            )
        } else {
            label.color(color::BURN_DISABLED_TEXT)
        };
        div()
            .id(self.id)
            // Tests find the button by its id.
            .debug_selector(|| selector)
            .role(gpui::Role::Button)
            .aria_label("Burn")
            .when_some(self.disabled_reason, |el, reason| {
                el.aria_description(reason)
            })
            .when_some(focus, |el, handle| el.track_focus(&handle))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S3)
            .h(size::BURN_HEIGHT)
            .px(px(34.))
            .rounded(radius::LG)
            .border(px(3.))
            .child(
                svg()
                    .path(Icon::Burn.path())
                    .size(px(28.))
                    .flex_none()
                    .text_color(if enabled {
                        color::NEON_BURN
                    } else {
                        color::BURN_DISABLED_TEXT
                    }),
            )
            .child(label)
            .when(ring_shows, |el| el.child(focus_ring(radius::LG)))
            .map(|el| {
                if enabled {
                    el.border_color(color::NEON_BURN)
                        .bg(linear_gradient(
                            180.,
                            gpui::linear_color_stop(color::BURN_BG_TOP, 0.),
                            gpui::linear_color_stop(color::BURN_BG_BOTTOM, 1.),
                        ))
                        .shadow(vec![
                            shadow(color::NEON_BURN_GLOW, 22., false),
                            shadow(inner_glow, 14., true),
                        ])
                        .cursor_pointer()
                        .hover(|style| {
                            style.shadow(vec![
                                shadow(
                                    Rgba {
                                        a: 0.95,
                                        ..color::NEON_BURN
                                    },
                                    32.,
                                    false,
                                ),
                                shadow(
                                    Rgba {
                                        a: 0.6,
                                        ..color::NEON_BURN
                                    },
                                    18.,
                                    true,
                                ),
                            ])
                        })
                        .when_some(self.on_click, |el, handler| el.on_click(handler))
                } else {
                    el.border_dashed()
                        .border_color(color::BURN_DISABLED_BORDER)
                        .bg(color::DENIM_800)
                }
            })
    }
}
