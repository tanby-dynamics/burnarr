use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
};

use crate::{
    Ground, TitleBar, TitleBarButton, TitleBarVersion, focus_visible,
    tokens::{color, font, typography},
};

/// Every Burnarr window: the title bar over the denim ground, with the
/// window's regions as children of the ground. See "The window" in
/// `docs/design/patterns.md`.
#[derive(IntoElement, Default)]
pub struct WindowFrame {
    version: Option<TitleBarVersion>,
    document: Option<SharedString>,
    unsaved: bool,
    document_button: Option<TitleBarButton>,
    menu_bar: Option<AnyElement>,
    close_disabled: bool,
    children: Vec<AnyElement>,
}

impl WindowFrame {
    pub fn new() -> Self {
        Self::default()
    }

    /// The app's version, after the wordmark ([`TitleBar::version`]).
    pub fn version(mut self, version: TitleBarVersion) -> Self {
        self.version = Some(version);
        self
    }

    /// The open document's name, shown in the title bar.
    pub fn document(mut self, name: impl Into<SharedString>) -> Self {
        self.document = Some(name.into());
        self
    }

    /// Marks the document as having unsaved changes ([`TitleBar::unsaved`]).
    pub fn unsaved(mut self, unsaved: bool) -> Self {
        self.unsaved = unsaved;
        self
    }

    /// The button after the document's name ([`TitleBar::document_button`]).
    pub fn document_button(mut self, button: TitleBarButton) -> Self {
        self.document_button = Some(button);
        self
    }

    /// The menu bar ([`crate::MenuBar`]) in the title bar.
    pub fn menu_bar(mut self, menu_bar: impl IntoElement) -> Self {
        self.menu_bar = Some(menu_bar.into_any_element());
        self
    }

    /// Turns the title bar's close button off ([`TitleBar::close_disabled`]).
    pub fn close_disabled(mut self, disabled: bool) -> Self {
        self.close_disabled = disabled;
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
        let mut title_bar = TitleBar::new()
            .unsaved(self.unsaved)
            .close_disabled(self.close_disabled);
        if let Some(version) = self.version {
            title_bar = title_bar.version(version);
        }
        if let Some(name) = self.document {
            title_bar = title_bar.document(name);
        }
        if let Some(button) = self.document_button {
            title_bar = title_bar.document_button(button);
        }
        if let Some(menu_bar) = self.menu_bar {
            title_bar = title_bar.menu_bar(menu_bar);
        }
        let body = typography::BODY.apply(div());
        body.flex()
            .flex_col()
            .size_full()
            .font_family(font::UI)
            .text_color(color::TEXT_PRIMARY)
            .child(focus_visible::watch_mouse_presses())
            .child(title_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Ground::new().children(self.children)),
            )
    }
}
