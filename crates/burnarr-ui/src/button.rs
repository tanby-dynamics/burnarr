use gpui::{
    App, BoxShadow, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Rgba, SharedString, StatefulInteractiveElement, Styled, Window, div,
    point, prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, font, glow, radius, size, space},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Secondary,
}

/// A text button (`.btn` in `components.css`). The primary and secondary
/// variants exist so far. See "Buttons" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Button {
    variant: Variant,
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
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

    fn new(variant: Variant, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            variant,
            id: id.into(),
            label: label.into(),
            icon: None,
            on_click: None,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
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

fn glow_shadow(color: Rgba, blur: gpui::Pixels) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: px(0.),
        inset: false,
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tint = Rgba {
            a: 0.12,
            ..color::NEON_CYAN
        };
        let group = SharedString::from(format!("btn-{:?}", self.id));
        div()
            .id(self.id)
            .group(group.clone())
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
            .map(|el| match self.variant {
                Variant::Primary => el
                    .border_2()
                    .border_color(color::NEON_CYAN)
                    .bg(color::DENIM_900)
                    .text_color(color::NEON_CYAN)
                    .shadow(vec![glow_shadow(color::NEON_CYAN_GLOW, glow::SOFT_BLUR)])
                    .hover(|style| {
                        style
                            .bg(tint)
                            .text_color(color::TEXT_CYAN_HOVER)
                            .shadow(vec![glow_shadow(color::NEON_CYAN_GLOW, glow::HOT_BLUR)])
                    }),
                Variant::Secondary => el
                    .border_1()
                    .border_color(color::DENIM_500)
                    .bg(color::DENIM_800)
                    .text_color(color::TEXT_PRIMARY)
                    .hover(|style| style.bg(color::DENIM_600)),
            })
            .when_some(self.icon, |el, icon| {
                let (color, hover) = match self.variant {
                    Variant::Primary => (color::NEON_CYAN, color::TEXT_CYAN_HOVER),
                    Variant::Secondary => (color::TEXT_PRIMARY, color::TEXT_PRIMARY),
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
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}
