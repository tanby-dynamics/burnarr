use gpui::{
    App, IntoElement, ParentElement, RenderOnce, Rgba, SharedString, Styled, Window, div, px, svg,
};

use crate::{
    Icon,
    tokens::{color, radius, space, typography},
};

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
/// `text-primary`. See "Alerts" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Alert {
    kind: AlertKind,
    text: SharedString,
}

impl Alert {
    pub fn new(kind: AlertKind, text: impl Into<SharedString>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }

    /// `.alert--error`.
    pub fn error(text: impl Into<SharedString>) -> Self {
        Self::new(AlertKind::Error, text)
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
                    .text_color(color::TEXT_PRIMARY)
                    .child(self.text),
            )
    }
}
