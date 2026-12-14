use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
};

use crate::{
    Ground, TitleBar,
    tokens::{color, font, typography},
};

/// Every Burnarr window: the title bar over the denim ground, with the
/// window's regions as children of the ground. See "The window" in
/// `docs/design/patterns.md`.
#[derive(IntoElement, Default)]
pub struct WindowFrame {
    document: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl WindowFrame {
    pub fn new() -> Self {
        Self::default()
    }

    /// The open document's name, shown in the title bar.
    pub fn document(mut self, name: impl Into<SharedString>) -> Self {
        self.document = Some(name.into());
        self
    }
}

impl ParentElement for WindowFrame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for WindowFrame {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let title_bar = match self.document {
            Some(name) => TitleBar::new().document(name),
            None => TitleBar::new(),
        };
        let body = typography::BODY.apply(div());
        body.flex()
            .flex_col()
            .size_full()
            .font_family(font::UI)
            .text_color(color::TEXT_PRIMARY)
            .child(title_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Ground::new().children(self.children)),
            )
    }
}
