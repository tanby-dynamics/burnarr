use gpui::{
    App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Rgba, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, radius, size, space, typography},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Which signal an [`Alert`] carries, and so its colour and icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    Info,
    Ok,
    Warn,
    Error,
}

impl AlertKind {
    fn color(self) -> Rgba {
        match self {
            AlertKind::Info => color::NEON_CYAN,
            AlertKind::Ok => color::NEON_OK,
            AlertKind::Warn => color::NEON_WARN,
            AlertKind::Error => color::NEON_ERROR,
        }
    }

    fn icon(self) -> Icon {
        match self {
            AlertKind::Info => Icon::Info,
            AlertKind::Ok => Icon::CheckCircle,
            AlertKind::Warn => Icon::Warn,
            AlertKind::Error => Icon::Error,
        }
    }
}

/// An inline message about the region it sits at the top of (`.alert` in
/// `components.css`): a signal-coloured border and icon, with the text in
/// `text-primary`, and optionally a dismiss button. See "Alerts" in
/// `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Alert {
    kind: AlertKind,
    text: SharedString,
    body: Option<SharedString>,
    dismiss: Option<(SharedString, ClickHandler)>,
}

impl Alert {
    pub fn new(kind: AlertKind, text: impl Into<SharedString>) -> Self {
        Self {
            kind,
            text: text.into(),
            body: None,
            dismiss: None,
        }
    }

    /// `.alert--error`.
    pub fn error(text: impl Into<SharedString>) -> Self {
        Self::new(AlertKind::Error, text)
    }

    /// `.alert--warn`.
    pub fn warn(text: impl Into<SharedString>) -> Self {
        Self::new(AlertKind::Warn, text)
    }

    /// Makes the text a title (`.alert__title`) and puts `body` under it:
    /// what happened, then what to do. For a failed burn.
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Adds a close button (`.alert__dismiss`) that calls `handler`. `id`
    /// names the button; it is also its debug selector in tests.
    pub fn on_dismiss(
        mut self,
        id: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.dismiss = Some((id.into(), Box::new(handler)));
        self
    }
}

impl RenderOnce for Alert {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let signal = self.kind.color();
        typography::BODY
            .apply(div())
            .flex()
            .items_start()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            .border_1()
            .border_color(signal)
            .rounded(radius::MD)
            .bg(color::DENIM_900)
            .child(
                svg()
                    .path(self.kind.icon().path())
                    .flex_none()
                    .size(px(20.))
                    .mt(px(1.))
                    .text_color(signal),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .text_color(color::TEXT_PRIMARY)
                    .map(|el| match self.body {
                        Some(body) => el
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.text))
                            .child(div().text_color(color::TEXT_BODY).child(body)),
                        None => el.child(self.text),
                    }),
            )
            .when_some(self.dismiss, |el, (id, handler)| {
                let selector = id.to_string();
                // `.alert__dismiss`: a full-size target that reaches into the
                // alert's padding instead of making it taller.
                el.child(
                    div()
                        .id(ElementId::Name(id.clone()))
                        .debug_selector(move || selector)
                        .group(id.clone())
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
                                .group_hover(id, |style| style.text_color(color::TEXT_PRIMARY)),
                        )
                        .on_click(handler),
                )
            })
    }
}
