use gpui::{
    App, BoxShadow, ClickEvent, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, Rgba, SharedString, StatefulInteractiveElement, Styled,
    Window, div, point, prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, focus, font, glow, radius, size, space},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Secondary,
    Danger,
}

/// A text button (`.btn` in `components.css`): primary, secondary and
/// danger. See "Buttons" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Button {
    variant: Variant,
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    focus: Option<FocusHandle>,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// `.btn--primary`: cyan border and text, soft glow; hot glow on hover.
    /// The one action per region the user most likely wants.
    pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(Variant::Primary, id, label)
    }

    /// `.btn--secondary`: a quiet denim button for the region's other actions.
    pub fn secondary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(Variant::Secondary, id, label)
    }

    /// `.btn--danger`: red border and text, for the action of a destructive
    /// confirm ("Stop and close").
    pub fn danger(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(Variant::Danger, id, label)
    }

    fn new(variant: Variant, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            variant,
            id: id.into(),
            label: label.into(),
            icon: None,
            focus: None,
            disabled: false,
            on_click: None,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Makes the button take keyboard focus through `handle`. Enter and
    /// Space click it while it has focus, and the yellow focus ring shows
    /// when the last input was the keyboard.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// `.btn:disabled`: a dashed `denim-500` border, dim text and no glow,
    /// whatever the variant. It takes no focus and ignores clicks. Write
    /// the reason beside it (design rule 8).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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

/// A glow: light all round, in a signal's glow colour, `glow::SOFT_BLUR`
/// or `glow::HOT_BLUR` wide.
pub(crate) fn glow_shadow(color: Rgba, blur: gpui::Pixels) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: px(0.),
        inset: false,
    }
}

/// Whether `handle` has focus and the keyboard put it there: when the
/// yellow focus ring shows.
pub(crate) fn shows_ring(handle: Option<&FocusHandle>, window: &Window) -> bool {
    handle.is_some_and(|h| h.is_focused(window) && window.last_input_was_keyboard())
}

/// The yellow focus ring, `focus::OFFSET` outside a control with `radius`
/// corners. GPUI has no outline, so it is a border on an absolute child.
pub(crate) fn focus_ring(radius: gpui::Pixels) -> impl IntoElement {
    let outset = -(focus::OFFSET + focus::WIDTH);
    div()
        .absolute()
        .top(outset)
        .left(outset)
        .right(outset)
        .bottom(outset)
        .border(focus::WIDTH)
        .border_color(focus::COLOR)
        .rounded(radius + focus::OFFSET)
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tint = |signal: Rgba| Rgba { a: 0.12, ..signal };
        let disabled = self.disabled;
        let focus = self.focus.filter(|_| !disabled);
        let on_click = self.on_click.filter(|_| !disabled);
        let ring = shows_ring(focus.as_ref(), window);
        let group = SharedString::from(format!("btn-{:?}", self.id));
        div()
            .id(self.id)
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(space::S2)
            .h(size::TARGET_MIN)
            // `.btn` padding: 0 22px.
            .px(px(22.))
            .rounded(radius::MD)
            .font_family(font::UI)
            .text_size(px(15.))
            .font_weight(FontWeight(600.))
            .line_height(px(15.))
            .when_some(focus, |el, handle| el.track_focus(&handle))
            .map(|el| match self.variant {
                _ if disabled => el
                    .border_1()
                    .border_dashed()
                    .border_color(color::DENIM_500)
                    .text_color(color::TEXT_DIM),
                Variant::Primary => el
                    .border_2()
                    .border_color(color::NEON_CYAN)
                    .bg(color::DENIM_900)
                    .text_color(color::NEON_CYAN)
                    .shadow(vec![glow_shadow(color::NEON_CYAN_GLOW, glow::SOFT_BLUR)])
                    .hover(|style| {
                        style
                            .bg(tint(color::NEON_CYAN))
                            .text_color(color::TEXT_CYAN_HOVER)
                            .shadow(vec![glow_shadow(color::NEON_CYAN_GLOW, glow::HOT_BLUR)])
                    }),
                Variant::Secondary => el
                    .border_1()
                    .border_color(color::DENIM_500)
                    .bg(color::DENIM_800)
                    .text_color(color::TEXT_PRIMARY)
                    .hover(|style| style.bg(color::DENIM_600)),
                Variant::Danger => el
                    .border_2()
                    .border_color(color::NEON_ERROR)
                    .bg(color::DENIM_900)
                    .text_color(color::NEON_ERROR)
                    .shadow(vec![glow_shadow(color::NEON_ERROR_GLOW, glow::SOFT_BLUR)])
                    .hover(|style| {
                        style
                            .bg(tint(color::NEON_ERROR))
                            .shadow(vec![glow_shadow(color::NEON_ERROR_GLOW, glow::HOT_BLUR)])
                    }),
            })
            .when_some(self.icon, |el, icon| {
                let (color, hover) = match self.variant {
                    _ if disabled => (color::TEXT_DIM, color::TEXT_DIM),
                    Variant::Primary => (color::NEON_CYAN, color::TEXT_CYAN_HOVER),
                    Variant::Secondary => (color::TEXT_PRIMARY, color::TEXT_PRIMARY),
                    Variant::Danger => (color::NEON_ERROR, color::NEON_ERROR),
                };
                el.child(
                    svg()
                        .path(icon.path())
                        .size(px(18.))
                        .flex_none()
                        .text_color(color)
                        .group_hover(group, |style| style.text_color(hover)),
                )
            })
            .child(self.label)
            .when(ring, |el| el.child(focus_ring(radius::MD)))
            .when_some(on_click, |el, handler| el.on_click(handler))
    }
}
