//! When the yellow focus ring shows: as CSS `:focus-visible` decides it in a
//! browser, which is what `docs/design/` is written in.
//!
//! A focused text input always shows it. Any other control shows it while
//! the last press, in any window, was a key rather than a mouse button.
//! GPUI's own `Window::last_input_was_keyboard` turns false whenever the
//! mouse merely moves, which would hide the ring at a twitch of the mouse.

use gpui::{
    App, DispatchPhase, FocusHandle, Global, InteractiveElement, IntoElement, MouseDownEvent,
    Pixels, Styled, Window, canvas, div,
};

use crate::tokens::focus;

/// Whether the last press was a key (`true`) or a mouse button.
#[derive(Default)]
struct KeyPressedLast(bool);

impl Global for KeyPressedLast {}

fn set_key_pressed_last(pressed: bool, window: &mut Window, cx: &mut App) {
    if cx.default_global::<KeyPressedLast>().0 != pressed {
        cx.set_global(KeyPressedLast(pressed));
        window.refresh();
    }
}

/// Starts watching for key presses. [`crate::init`] calls it; mouse presses
/// are watched by [`watch_mouse_presses`] in every [`crate::WindowFrame`].
pub(crate) fn init(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        // A modifier on its own, like Shift held before a click, is no key
        // press.
        if !event.keystroke.is_modifier_key() {
            set_key_pressed_last(true, window, cx);
        }
    })
    .detach();
}

/// An empty element that notes every mouse press in its window, wherever it
/// lands.
pub(crate) fn watch_mouse_presses() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    set_key_pressed_last(false, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Whether a control, other than a text input, that takes focus through
/// `handle` shows the yellow focus ring: while it has focus and the last
/// press was a key. Every component decides its ring with this; use it for
/// a ring drawn outside them, like a list's focused row.
pub fn shows_focus_ring(handle: &FocusHandle, window: &Window, cx: &App) -> bool {
    handle.is_focused(window) && cx.try_global::<KeyPressedLast>().is_some_and(|k| k.0)
}

/// [`shows_focus_ring`] for a component whose focus is optional.
pub(crate) fn shows_ring(handle: Option<&FocusHandle>, window: &Window, cx: &App) -> bool {
    handle.is_some_and(|h| shows_focus_ring(h, window, cx))
}

/// The yellow focus ring, `focus::OFFSET` outside a control with `radius`
/// corners. GPUI has no outline, so it is a border on an absolute child.
pub(crate) fn focus_ring(radius: Pixels) -> impl IntoElement {
    let outset = -(focus::OFFSET + focus::WIDTH);
    div()
        .debug_selector(|| "focus-ring".to_owned())
        .absolute()
        .top(outset)
        .left(outset)
        .right(outset)
        .bottom(outset)
        .border(focus::WIDTH)
        .border_color(focus::COLOR)
        .rounded(radius + focus::OFFSET)
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Modifiers, MouseButton,
        ParentElement, Render, TestAppContext, VisualTestContext, Window, point, px,
    };

    use crate::{Button, TextInput, WindowFrame};

    struct Host {
        button: FocusHandle,
        input: Entity<TextInput>,
    }

    impl Render for Host {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            WindowFrame::new()
                .child(Button::secondary("button", "Cancel").focus(&self.button))
                .child(self.input.clone())
        }
    }

    /// A window with a focusable button and a text input, neither focused.
    fn host(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(super::init);
        cx.add_window_view(|_, cx| Host {
            button: cx.focus_handle(),
            input: cx.new(|cx| TextInput::new("Summer mix", cx)),
        })
    }

    fn focus_button(host: &Entity<Host>, cx: &mut VisualTestContext) {
        let handle = host.read_with(cx, |host, _| host.button.clone());
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
    }

    fn focus_input(host: &Entity<Host>, cx: &mut VisualTestContext) {
        let input = host.read_with(cx, |host, _| host.input.clone());
        cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
        cx.run_until_parked();
    }

    // Away from every control, so a press there moves no focus.
    const BLANK: (f32, f32) = (600., 500.);

    fn move_mouse(cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(point(px(BLANK.0), px(BLANK.1)), None, Modifiers::none());
        cx.run_until_parked();
    }

    fn press_mouse(cx: &mut VisualTestContext) {
        let at = point(px(BLANK.0), px(BLANK.1));
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    fn ring_shows(cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.debug_bounds("focus-ring").is_some()
    }

    #[gpui::test]
    fn a_focused_text_input_shows_the_ring_however_it_got_focus(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        press_mouse(cx);
        focus_input(&host, cx);
        assert!(ring_shows(cx), "focus moved after a mouse press");
        move_mouse(cx);
        assert!(ring_shows(cx), "the mouse moved");
        press_mouse(cx);
        assert!(ring_shows(cx), "the mouse pressed elsewhere");
    }

    #[gpui::test]
    fn a_ring_from_the_keyboard_stays_while_the_mouse_moves_and_goes_on_a_press(
        cx: &mut TestAppContext,
    ) {
        let (host, cx) = host(cx);
        cx.simulate_keystrokes("tab");
        focus_button(&host, cx);
        assert!(ring_shows(cx), "focused after a key press");
        move_mouse(cx);
        assert!(ring_shows(cx), "the mouse only moved");
        press_mouse(cx);
        assert!(!ring_shows(cx), "the mouse pressed");
    }

    #[gpui::test]
    fn focus_after_a_mouse_press_shows_no_ring_until_a_key_is_pressed(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        press_mouse(cx);
        focus_button(&host, cx);
        assert!(!ring_shows(cx), "focused after a mouse press");
        cx.simulate_keystrokes("shift");
        assert!(!ring_shows(cx), "a modifier on its own is no key press");
        cx.simulate_keystrokes("x");
        assert!(ring_shows(cx), "a key was pressed");
    }
}
