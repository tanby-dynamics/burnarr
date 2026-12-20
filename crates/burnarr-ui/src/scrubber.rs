use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, BoxShadow, DispatchPhase, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Window, actions,
    canvas, div, point, prelude::FluentBuilder, px, relative,
};

use crate::button::{focus_ring, shows_ring};
use crate::tokens::{color, radius, size};

actions!(
    burnarr_scrubber,
    [
        /// ←: back a step.
        SeekBack,
        /// →: forward a step.
        SeekForward,
        /// Home: the start.
        SeekStart,
        /// End: near the end.
        SeekEnd,
    ]
);

/// The key context a focused [`Scrubber`] sets. Its keys are bound here only.
pub const SCRUBBER_CONTEXT: &str = "Scrubber";

/// ←, →, Home and End on a focused scrubber. [`crate::init`] calls this.
pub fn bind_scrubber_keys(cx: &mut App) {
    let scrubber = Some(SCRUBBER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", SeekBack, scrubber),
        KeyBinding::new("right", SeekForward, scrubber),
        KeyBinding::new("home", SeekStart, scrubber),
        KeyBinding::new("end", SeekEnd, scrubber),
    ]);
}

/// Where the user asked a [`Scrubber`] to go. It knows nothing of time:
/// the caller decides how long a step is and what "near the end" means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seek {
    /// A click or drag at this fraction of the way along, 0 to 1.
    To(f32),
    /// ←.
    Back,
    /// →.
    Forward,
    /// Home.
    Start,
    /// End.
    End,
}

type SeekHandler = Rc<dyn Fn(&Seek, &mut Window, &mut App)>;

/// `.scrubber`: a thin bar that shows how far through something is and
/// seeks it, such as the preview deck's position. Clicking jumps, dragging
/// moves live, and while it has focus ←/→ step and Home/End go to the ends.
/// It is a slider for assistive technology. See "Preview deck" in
/// `docs/design/components.md`.
///
/// Its hit target is the full 44px tall; the bar is 6px. It never gets
/// narrower than 120px. `id` is also its debug selector.
#[derive(IntoElement)]
pub struct Scrubber {
    id: SharedString,
    label: SharedString,
    fill: f32,
    value: SharedString,
    focus: Option<FocusHandle>,
    on_seek: Option<SeekHandler>,
}

impl Scrubber {
    /// `label` names it ("Preview position").
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            fill: 0.,
            value: SharedString::default(),
            focus: None,
            on_seek: None,
        }
    }

    /// How far along it is, 0 to 1.
    pub fn fill(mut self, fill: f32) -> Self {
        self.fill = fill;
        self
    }

    /// Its value for assistive technology, such as the elapsed time.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    /// Makes it take keyboard focus through `handle`, for its keys and the
    /// Tab order. The yellow focus ring shows when the keyboard put focus
    /// there.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// A click, a drag step or a key asked to seek.
    pub fn on_seek(mut self, handler: impl Fn(&Seek, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(handler));
        self
    }
}

/// The fraction of the way along `bounds` that `position` is, 0 to 1.
fn fraction_at(position: Point<Pixels>, bounds: Bounds<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width);
    if width <= 0. {
        return 0.;
    }
    (f32::from(position.x - bounds.origin.x) / width).clamp(0., 1.)
}

fn glow(color: Rgba, blur: Pixels) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: px(0.),
        inset: false,
    }
}

impl RenderOnce for Scrubber {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fill = self.fill.clamp(0., 1.);
        let ring_shows = shows_ring(self.focus.as_ref(), window);
        // Whether a press on the bar is still held, across frames.
        let dragging = window.use_keyed_state(
            ElementId::Name(format!("{}-dragging", self.id).into()),
            cx,
            |_, _| false,
        );
        // The bar's bounds this frame, for turning the cursor into a place.
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let selector = self.id.clone();
        let seek = self.on_seek;
        let focus = self.focus;
        div()
            .id(ElementId::Name(self.id.clone()))
            .debug_selector(move || selector.to_string())
            .key_context(SCRUBBER_CONTEXT)
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_value(self.value)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(f64::from(fill * 100.))
            .when_some(focus.clone(), |el, handle| el.track_focus(&handle))
            .relative()
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(120.))
            .h(size::TARGET_MIN)
            .cursor_pointer()
            .child(
                // The 6px bar and its magenta fill.
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded(radius::PILL)
                    .bg(color::DENIM_500)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fill))
                            .rounded(radius::PILL)
                            .bg(color::NEON_PLAY)
                            .when(fill > 0., |el| {
                                el.shadow(vec![glow(
                                    Rgba {
                                        a: 0.8,
                                        ..color::NEON_PLAY
                                    },
                                    px(8.),
                                )])
                            }),
                    ),
            )
            .when(ring_shows, |el| el.child(focus_ring(radius::SM)))
            .child({
                let (bounds, dragging, seek) = (bounds.clone(), dragging.clone(), seek.clone());
                canvas(
                    move |area, _, _| bounds.set(Some(area)),
                    move |area, _, window, _| {
                        let (moved, held) = (seek.clone(), dragging.clone());
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !*held.read(cx) {
                                return;
                            }
                            if event.pressed_button != Some(MouseButton::Left) {
                                held.update(cx, |held, _| *held = false);
                                return;
                            }
                            if let Some(seek) = &moved {
                                seek(&Seek::To(fraction_at(event.position, area)), window, cx);
                            }
                        });
                        let held = dragging.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && *held.read(cx) {
                                held.update(cx, |held, _| *held = false);
                            }
                        });
                    },
                )
                .absolute()
                .size_full()
            })
            .on_mouse_down(MouseButton::Left, {
                let seek = seek.clone();
                move |event, window, cx| {
                    if let Some(handle) = &focus {
                        window.focus(handle, cx);
                    }
                    dragging.update(cx, |held, _| *held = true);
                    if let (Some(seek), Some(area)) = (&seek, bounds.get()) {
                        seek(&Seek::To(fraction_at(event.position, area)), window, cx);
                    }
                }
            })
            .when_some(seek, |el, seek| {
                let key = move |to: Seek| {
                    let seek = seek.clone();
                    move |window: &mut Window, cx: &mut App| seek(&to, window, cx)
                };
                let (back, forward, start, end) = (
                    key(Seek::Back),
                    key(Seek::Forward),
                    key(Seek::Start),
                    key(Seek::End),
                );
                el.on_action(move |_: &SeekBack, window, cx| back(window, cx))
                    .on_action(move |_: &SeekForward, window, cx| forward(window, cx))
                    .on_action(move |_: &SeekStart, window, cx| start(window, cx))
                    .on_action(move |_: &SeekEnd, window, cx| end(window, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    #[test]
    fn a_place_on_the_bar_is_the_fraction_of_the_way_along_it() {
        let bar = Bounds::new(point(px(100.), px(0.)), size(px(200.), px(44.)));
        assert_eq!(fraction_at(point(px(150.), px(20.)), bar), 0.25);
        assert_eq!(fraction_at(point(px(40.), px(20.)), bar), 0., "before it");
        assert_eq!(fraction_at(point(px(900.), px(20.)), bar), 1., "past it");
    }
}
