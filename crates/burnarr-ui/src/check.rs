use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, prelude::FluentBuilder,
    px, svg,
};

use crate::Icon;
use crate::tokens::{color, radius, size, typography};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.check`: a checkbox and its label, the whole 44px row the target. See
/// "Form controls" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Check {
    id: SharedString,
    label: SharedString,
    checked: bool,
    on_click: Option<ClickHandler>,
}

impl Check {
    /// `id` is also its debug selector.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            on_click: None,
        }
    }

    /// Called on each click; the caller flips its own state.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Check {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let selector = self.id.clone();
        typography::BODY
            .apply(div())
            .id(ElementId::Name(self.id))
            .debug_selector(move || selector.to_string())
            .role(Role::CheckBox)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .min_h(size::TARGET_MIN)
            .text_color(color::TEXT_PRIMARY)
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::SM)
                    .border_2()
                    .border_color(color::NEON_CYAN)
                    .when(checked, |el| {
                        el.bg(color::NEON_CYAN).child(
                            svg()
                                .path(Icon::Check.path())
                                .size(px(14.))
                                .text_color(color::DENIM_900),
                        )
                    }),
            )
            .child(self.label)
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}
