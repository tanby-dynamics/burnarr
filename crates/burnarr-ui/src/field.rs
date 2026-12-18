use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::TrackedText;
use crate::tokens::{color, typography};

/// `.field`: a `.label` caption over a control, 6px apart, and a red
/// `.field__error` under it while there is one. See "Form controls" in
/// `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Field {
    label: SharedString,
    control: AnyElement,
    error: Option<SharedString>,
    error_selector: Option<String>,
}

impl Field {
    pub fn new(label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            label: label.into(),
            control: control.into_any_element(),
            error: None,
            error_selector: None,
        }
    }

    /// The field error, if there is one. Mark the control invalid too.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    /// Names the error for tests: `"{selector}: {error}"`.
    pub fn error_selector(mut self, selector: impl Into<String>) -> Self {
        self.error_selector = Some(selector.into());
        self
    }
}

impl RenderOnce for Field {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let selector = self.error_selector;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(TrackedText::new(self.label, typography::LABEL).color(color::TEXT_MUTED))
            .child(self.control)
            .when_some(self.error, |el, error| {
                el.child(
                    typography::SMALL
                        .apply(div())
                        .when_some(selector, |el, selector| {
                            let error = error.clone();
                            el.debug_selector(move || format!("{selector}: {error}"))
                        })
                        .text_color(color::NEON_ERROR)
                        .child(error),
                )
            })
    }
}
