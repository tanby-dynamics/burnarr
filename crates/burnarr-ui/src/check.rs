use gpui::{
    App, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div,
    prelude::FluentBuilder, px, svg,
};

use crate::Icon;
use crate::button::focus_ring;
use crate::focus_visible::shows_ring;
use crate::tokens::{color, radius, size, typography};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.check`: a checkbox and its label, the whole 44px row the target. See
/// "Form controls" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Check {
    id: SharedString,
    label: SharedString,
    checked: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl Check {
    /// `id` is also its debug selector.
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            focus: None,
            on_click: None,
        }
    }

    /// Makes the row take keyboard focus through `handle`: Space and Enter
    /// click it, and the yellow focus ring shows when the keyboard put
    /// focus there.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let ring_shows = shows_ring(self.focus.as_ref(), window, cx);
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
            .when_some(self.focus, |el, handle| el.track_focus(&handle))
            .relative()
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
            .when(ring_shows, |el| el.child(focus_ring(radius::SM)))
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}
