use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Rgba,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, radius, size, space, typography},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// An inline message about the region it sits at the top of (`.alert` in
/// `components.css`). Only the warning kind exists so far. See "Alerts" in
/// `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Alert {
    id: SharedString,
    icon: Icon,
    color: Rgba,
    text: SharedString,
    on_dismiss: Option<ClickHandler>,
}

impl Alert {
    /// `.alert--warn`: yellow border and warn icon.
    pub fn warn(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: Icon::Warn,
            color: color::NEON_WARN,
            text: text.into(),
            on_dismiss: None,
        }
    }

    /// Adds a close button (`.alert__dismiss`) that calls `handler`.
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Alert {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let group = SharedString::from(format!("{id}-dismiss"));
        let alert_selector = id.to_string();
        let dismiss_selector = group.to_string();
        typography::BODY
            .apply(div())
            .id(ElementId::Name(id))
            .debug_selector(move || alert_selector)
            .flex()
            .flex_none()
            .items_start()
            .gap(space::S3)
            .py(space::S3)
            .px(space::S4)
            .border_1()
            .border_color(self.color)
            .rounded(radius::MD)
            .bg(color::DENIM_900)
            .child(
                svg()
                    .path(self.icon.path())
                    .size(px(20.))
                    .flex_none()
                    .mt(px(1.))
                    .text_color(self.color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(color::TEXT_PRIMARY)
                    .child(self.text),
            )
            .when_some(self.on_dismiss, |el, handler| {
                // `.alert__dismiss`: a full-size target that reaches into the
                // alert's padding instead of making it taller.
                el.child(
                    div()
                        .id(ElementId::Name(group.clone()))
                        .debug_selector(move || dismiss_selector)
                        .group(group.clone())
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(size::TARGET_MIN)
                        .my(-space::S3)
                        .mr(-space::S2)
                        .rounded(radius::MD)
                        .child(
                            svg()
                                .path(Icon::Close.path())
                                .size(px(16.))
                                .text_color(color::TEXT_MUTED)
                                .group_hover(group, |style| style.text_color(color::TEXT_PRIMARY)),
                        )
                        .on_click(handler),
                )
            })
    }
}
