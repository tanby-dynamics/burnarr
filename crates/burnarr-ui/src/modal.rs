use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, RenderOnce, Styled, Window, actions, div, prelude::FluentBuilder, px,
};

use crate::tokens::{color, size};

actions!(
    burnarr_modal,
    [
        /// Escape: closes the modal the way Cancel would.
        Dismiss,
        /// Tab: the modal's next control, wrapping round.
        FocusNextControl,
        /// Shift+Tab: the modal's previous control, wrapping round.
        FocusPreviousControl,
    ]
);

/// The key context a [`ModalOverlay`] sets. Its keys are bound here only.
pub const MODAL_CONTEXT: &str = "Modal";

/// Escape, Tab and Shift+Tab inside a modal. [`crate::init`] calls this.
pub fn bind_modal_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some(MODAL_CONTEXT)),
        KeyBinding::new("tab", FocusNextControl, Some(MODAL_CONTEXT)),
        KeyBinding::new("shift-tab", FocusPreviousControl, Some(MODAL_CONTEXT)),
    ]);
}

type DismissHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The layer under a dialog (`.scrim` in `components.css`): it dims and
/// blocks the window below the title bar, keeps keyboard focus among the
/// dialog's controls, and gives Escape to [`ModalOverlay::on_dismiss`].
///
/// The title bar stays uncovered, so the window can still be dragged,
/// minimised, maximised and closed. App shortcuts are inert as long as the
/// overlay is not inside the element that handles them: render it from a
/// prompt, or as a sibling of the window's content, never as its child.
#[derive(IntoElement)]
pub struct ModalOverlay {
    id: ElementId,
    focus_order: Vec<FocusHandle>,
    on_dismiss: Option<DismissHandler>,
    children: Vec<AnyElement>,
}

impl ModalOverlay {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            focus_order: Vec::new(),
            on_dismiss: None,
            children: Vec::new(),
        }
    }

    /// The dialog's focusable controls in Tab order. Tab and Shift+Tab go
    /// round these and never leave the dialog. Focus the first useful one
    /// when the modal opens.
    pub fn focus_order(mut self, handles: Vec<FocusHandle>) -> Self {
        self.focus_order = handles;
        self
    }

    /// What Escape does: cancel, like the dialog's Cancel or close button.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for ModalOverlay {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// Moves focus `step` places round `order` from the focused control, or to
/// the first control when none of them has focus.
fn cycle_focus(order: &[FocusHandle], step: isize, window: &mut Window, cx: &mut App) {
    if order.is_empty() {
        return;
    }
    let len = order.len() as isize;
    let next = match order.iter().position(|h| h.is_focused(window)) {
        Some(ix) => (ix as isize + step).rem_euclid(len) as usize,
        None => 0,
    };
    window.focus(&order[next], cx);
}

impl RenderOnce for ModalOverlay {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let order = Rc::new(self.focus_order);
        let (next, previous) = (order.clone(), order);
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            // The title bar's height, left uncovered.
            .child(div().flex_none().h(size::TARGET_MIN))
            .child(
                div()
                    .id(self.id)
                    .key_context(MODAL_CONTEXT)
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    // `.scrim` padding: 40px 20px.
                    .py(px(40.))
                    .px(px(20.))
                    .bg(color::SCRIM)
                    .occlude()
                    .on_action(move |_: &FocusNextControl, window, cx| {
                        cycle_focus(&next, 1, window, cx)
                    })
                    .on_action(move |_: &FocusPreviousControl, window, cx| {
                        cycle_focus(&previous, -1, window, cx)
                    })
                    .when_some(self.on_dismiss, |el, dismiss| {
                        el.on_action(move |_: &Dismiss, window, cx| dismiss(window, cx))
                    })
                    .children(self.children),
            )
    }
}
