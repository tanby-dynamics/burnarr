use std::rc::Rc;

use gpui::{
    App, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div,
    prelude::FluentBuilder, px, relative, svg,
};

use crate::button::focus_ring;
use crate::focus_visible::shows_ring;
use crate::tokens::{color, radius, shadow, size, space, typography};
use crate::{Icon, TrackedText};

type OpenHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// `.select--readout`: a dropdown whose values are readouts by nature
/// (write speed), VT323 in lime. The caller holds which option is chosen
/// and whether the list is open. See "Form controls" in
/// `docs/design/components.md`.
///
/// Debug selectors: `id` on the closed control, `{id}-option-{ix}` on each
/// option of the open list.
#[derive(IntoElement)]
pub struct ReadoutSelect {
    id: SharedString,
    label: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    open: bool,
    focus: Option<FocusHandle>,
    on_open: Option<OpenHandler>,
    on_select: Option<SelectHandler>,
}

impl ReadoutSelect {
    /// `label` names it for assistive technology ("Write speed").
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        options: Vec<SharedString>,
        selected: usize,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            options,
            selected,
            open: false,
            focus: None,
            on_open: None,
            on_select: None,
        }
    }

    /// Shows the list of options.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Makes the control take keyboard focus through `handle`. While it has
    /// focus, Enter and Space open and close the list, and Up and Down
    /// choose the previous or next option (through [`Self::on_select`]).
    /// The yellow focus ring shows when the keyboard put focus there.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// The list should open (`true`) or close (`false`): a press on the
    /// control, or a press anywhere outside the open list.
    pub fn on_open(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    /// An option was chosen. The caller closes the list.
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ReadoutSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let ring_shows = shows_ring(self.focus.as_ref(), window, cx);
        let (selected, last) = (self.selected, self.options.len().saturating_sub(1));
        let value = self.options.get(self.selected).cloned().unwrap_or_default();
        let selector = self.id.clone();
        let toggle = self.on_open.clone();
        let control = div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_expanded(open)
            .when_some(self.focus.clone(), |el, handle| el.track_focus(&handle))
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S3)
            .h(size::TARGET_MIN)
            .px(px(12.))
            .bg(color::DENIM_900)
            .border_1()
            .border_color(if open {
                color::NEON_CYAN
            } else {
                color::DENIM_500
            })
            .rounded(radius::MD)
            .cursor_pointer()
            .child(TrackedText::new(value, typography::READOUT).color(color::NEON_OK))
            .child(
                svg()
                    .path(Icon::Down.path())
                    .size(px(16.))
                    .flex_none()
                    .text_color(color::TEXT_MUTED),
            )
            .when(ring_shows, |el| el.child(focus_ring(radius::MD)))
            .when_some(toggle, |el, toggle| {
                // The list's press-outside closes it first, so a press on
                // the open control asks to close, not to reopen.
                let press = toggle.clone();
                el.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    press(&!open, window, cx)
                })
                // Enter and Space, while it has focus.
                .on_click(move |event, window, cx| {
                    if event.is_keyboard() {
                        toggle(&!open, window, cx)
                    }
                })
            })
            .when_some(self.on_select.clone(), |el, select| {
                el.on_key_down(move |event, window, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let next = match event.keystroke.key.as_str() {
                        "up" => selected.saturating_sub(1),
                        "down" => (selected + 1).min(last),
                        _ => return,
                    };
                    cx.stop_propagation();
                    if next != selected {
                        select(&next, window, cx);
                    }
                })
            });
        let list = open.then(|| {
            let close = self.on_open.clone();
            let id = self.id.clone();
            let options = self.options.iter().enumerate().map(|(ix, option)| {
                let chosen = ix == self.selected;
                let select = self.on_select.clone();
                let selector = format!("{id}-option-{ix}");
                div()
                    .id(("option", ix))
                    .debug_selector(move || selector)
                    .role(Role::ListBoxOption)
                    .aria_selected(chosen)
                    .flex()
                    .items_center()
                    .min_h(px(36.))
                    .px(px(10.))
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .when(chosen, |el| el.bg(color::DENIM_600))
                    .hover(|style| style.bg(color::DENIM_600))
                    .child(
                        TrackedText::new(option.clone(), typography::READOUT).color(if chosen {
                            color::NEON_OK
                        } else {
                            color::TEXT_PRIMARY
                        }),
                    )
                    .when_some(select, |el, select| {
                        el.on_click(move |_, window, cx| select(&ix, window, cx))
                    })
            });
            div()
                .id(SharedString::from(format!("{}-list", self.id)))
                .role(Role::ListBox)
                .aria_label(self.label.clone())
                .occlude()
                .flex()
                .flex_col()
                .min_w(px(160.))
                .p(px(6.))
                .bg(color::DENIM_800)
                .border_1()
                .border_color(color::DENIM_400)
                .rounded(radius::MD)
                .shadow(shadow::MENU.boxes())
                .children(options)
                .when_some(close, |el, close| {
                    el.on_mouse_down_out(move |_, window, cx| close(&false, window, cx))
                })
        });
        div().relative().child(control).children(list.map(|list| {
            div().absolute().left_0().top(relative(1.)).child(
                deferred(anchored().snap_to_window_with_margin(space::S2).child(list))
                    .with_priority(2),
            )
        }))
    }
}
