use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, radius, size},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A 44×44 icon-only button (`.icon-btn` in `components.css`). See "Icon
/// buttons and toolbar groups" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    danger: bool,
    disabled: bool,
    grouped: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// `label` is the accessible name: the action and, where it helps, the
    /// object ("Move selected tracks up").
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            danger: false,
            disabled: false,
            grouped: false,
            on_click: None,
        }
    }

    /// `.icon-btn--danger`: red, for remove.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Disabled: `text-dim`, no hover, clicks ignored. Show the reason
    /// nearby in text (design rule 8).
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

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tint = match (self.disabled, self.danger) {
            (true, _) => color::TEXT_DIM,
            (false, true) => color::NEON_ERROR,
            (false, false) => color::NEON_CYAN,
        };
        let selector = self.id.to_string();
        div()
            .id(self.id)
            // Tests find the button by its id.
            .debug_selector(|| selector)
            .role(gpui::Role::Button)
            .aria_label(self.label)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::TARGET_MIN)
            .when(!self.grouped, |el| el.rounded(radius::MD))
            .child(svg().path(self.icon.path()).size(px(20.)).text_color(tint))
            .when(!self.disabled, |el| {
                el.cursor_pointer()
                    .hover(|style| style.bg(color::DENIM_600))
                    .when_some(self.on_click, |el, handler| el.on_click(handler))
            })
    }
}

/// Related icon buttons in one bordered strip (`.toolbar-group`), with a
/// divider between each.
#[derive(IntoElement, Default)]
pub struct ToolbarGroup {
    buttons: Vec<IconButton>,
}

impl ToolbarGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn button(mut self, button: IconButton) -> Self {
        self.buttons.push(button);
        self
    }
}

impl RenderOnce for ToolbarGroup {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let buttons = self
            .buttons
            .into_iter()
            .enumerate()
            .map(|(ix, mut button)| {
                button.grouped = true;
                let el: AnyElement = if ix == 0 {
                    button.into_any_element()
                } else {
                    div()
                        .border_l_1()
                        .border_color(color::DENIM_500)
                        .child(button)
                        .into_any_element()
                };
                el
            });
        div()
            .flex()
            .flex_none()
            .overflow_hidden()
            .border_1()
            .border_color(color::DENIM_500)
            .rounded(radius::MD)
            .bg(color::DENIM_800)
            .children(buttons)
    }
}
