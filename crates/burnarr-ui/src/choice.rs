use gpui::{
    App, BoxShadow, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div,
    point, prelude::FluentBuilder, px,
};

use crate::tokens::{color, radius, space, typography};
use crate::{Badge, TrackedText, TypeStyle};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.choice`: one of a few rich options, such as a drive: radio, key
/// (VT323, a drive letter), name and one-line detail, and a status badge.
/// An unusable option stays choosable so its badge can say why. See
/// "Choice cards" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Choice {
    id: SharedString,
    key: SharedString,
    name: SharedString,
    detail: Option<SharedString>,
    badge: Option<Badge>,
    checked: bool,
    on_click: Option<ClickHandler>,
}

impl Choice {
    /// `id` is also its debug selector.
    pub fn new(
        id: impl Into<SharedString>,
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        checked: bool,
    ) -> Self {
        Self {
            id: id.into(),
            key: key.into(),
            name: name.into(),
            detail: None,
            badge: None,
            checked,
            on_click: None,
        }
    }

    /// The line under the name: "Blank CD-R · 79:59".
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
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

impl RenderOnce for Choice {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let ring = if checked {
            color::NEON_CYAN
        } else {
            color::DENIM_300
        };
        let selector = self.id.clone();
        div()
            .id(ElementId::Name(self.id))
            .debug_selector(move || selector.to_string())
            .role(Role::RadioButton)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .gap(px(14.))
            .min_h(px(68.))
            .px(space::S4)
            .py(space::S3)
            .border_2()
            .rounded(radius::MD)
            .cursor_pointer()
            .map(|el| {
                if checked {
                    el.border_color(color::NEON_CYAN)
                        .bg(color::DENIM_600)
                        .shadow(vec![BoxShadow {
                            color: color::NEON_CYAN_GLOW.into(),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(12.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                } else {
                    el.border_color(color::DENIM_500)
                        .bg(color::DENIM_900)
                        .hover(|style| style.border_color(color::DENIM_300))
                }
            })
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .rounded(radius::PILL)
                    .border_2()
                    .border_color(ring)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |el| {
                        el.child(
                            div()
                                .size(px(10.))
                                .rounded(radius::PILL)
                                .bg(color::NEON_CYAN),
                        )
                    }),
            )
            .child(
                div().w(px(40.)).flex_none().child(
                    TrackedText::new(
                        self.key,
                        TypeStyle {
                            size: px(34.),
                            line_height: 1.,
                            ..typography::READOUT
                        },
                    )
                    .color(ring),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        typography::ROW_TITLE
                            .apply(div())
                            .text_color(color::TEXT_PRIMARY)
                            .child(self.name),
                    )
                    .when_some(self.detail, |el, detail| {
                        el.child(
                            typography::SMALL
                                .apply(div())
                                .text_color(color::TEXT_MUTED)
                                .child(detail),
                        )
                    }),
            )
            .children(self.badge)
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}
