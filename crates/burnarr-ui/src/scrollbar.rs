use gpui::{
    App, Bounds, Corners, CursorStyle, DispatchPhase, ElementId, HitboxBehavior, IntoElement,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    RenderOnce, ScrollHandle, Styled, Window, bounds, canvas, div, fill, point, px, size,
};

use crate::tokens::{color, radius, space};

/// The thumb's shortest length, so a long list still leaves something to grab.
const MIN_THUMB: Pixels = px(24.);
/// The gap between the thumb and the sides of its track.
const THUMB_INSET: Pixels = px(3.);

/// The scrollbar of a well or panel that scrolls (`.well--scroll`, the track
/// list): a pill thumb in a 12px track, shown only when the content
/// overflows. Drag the thumb, or press the track to bring the thumb there.
/// Put it beside what it scrolls, after it, in a row that gives both the same
/// height. See "Scrolling well" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    scrolls: Scrolls,
}

impl Scrollbar {
    /// How wide it is, for lining up what sits above or below it.
    pub const WIDTH: Pixels = space::S3;

    /// For a GPUI [`list`](gpui::list). Build its state with
    /// [`ListState::measure_all`] so the thumb is the right length from the
    /// first frame.
    pub fn for_list(id: impl Into<ElementId>, list: &ListState) -> Self {
        Self {
            id: id.into(),
            scrolls: Scrolls::List(list.clone()),
        }
    }

    /// For a div with `overflow_y_scroll()` and `track_scroll(handle)`.
    pub fn for_scroll(id: impl Into<ElementId>, handle: &ScrollHandle) -> Self {
        Self {
            id: id.into(),
            scrolls: Scrolls::Div(handle.clone()),
        }
    }
}

/// What a scrollbar scrolls. Offsets here are positive: how far down.
#[derive(Clone)]
enum Scrolls {
    List(ListState),
    Div(ScrollHandle),
}

impl Scrolls {
    fn viewport(&self) -> Pixels {
        match self {
            Scrolls::List(list) => list.viewport_bounds().size.height,
            Scrolls::Div(handle) => handle.bounds().size.height,
        }
    }

    fn max_offset(&self) -> Pixels {
        match self {
            Scrolls::List(list) => list.max_offset_for_scrollbar().y,
            Scrolls::Div(handle) => handle.max_offset().y,
        }
    }

    fn offset(&self) -> Pixels {
        match self {
            Scrolls::List(list) => -list.scroll_px_offset_for_scrollbar().y,
            Scrolls::Div(handle) => -handle.offset().y,
        }
    }

    fn set_offset(&self, offset: Pixels) {
        match self {
            Scrolls::List(list) => list.set_offset_from_scrollbar(point(px(0.), -offset)),
            Scrolls::Div(handle) => {
                let x = handle.offset().x;
                handle.set_offset(point(x, -offset));
            }
        }
    }

    fn drag_started(&self) {
        if let Scrolls::List(list) = self {
            list.scrollbar_drag_started();
        }
    }

    fn drag_ended(&self) {
        if let Scrolls::List(list) = self {
            list.scrollbar_drag_ended();
        }
    }
}

/// Between frames: where the thumb was grabbed, from its top, while it is
/// being dragged.
#[derive(Default)]
struct Drag {
    grab: Option<Pixels>,
}

/// The thumb's top and length in a track `track` long, for a viewport
/// `viewport` long scrolled `offset` of at most `max_offset`. `None` when
/// everything fits.
fn thumb(
    track: Pixels,
    viewport: Pixels,
    max_offset: Pixels,
    offset: Pixels,
) -> Option<(Pixels, Pixels)> {
    if max_offset <= px(0.) || viewport <= px(0.) || track <= px(0.) {
        return None;
    }
    let length = (track * (viewport / (viewport + max_offset)))
        .max(MIN_THUMB)
        .min(track);
    let top = (track - length) * (offset.clamp(px(0.), max_offset) / max_offset);
    Some((top, length))
}

/// The scroll offset that puts the thumb's top at `top`: the inverse of
/// [`thumb`].
fn offset_for(top: Pixels, track: Pixels, length: Pixels, max_offset: Pixels) -> Pixels {
    let travel = track - length;
    if travel <= px(0.) {
        return px(0.);
    }
    max_offset * (top.clamp(px(0.), travel) / travel)
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drag = window.use_keyed_state(self.id.clone(), cx, |_, _| Drag::default());
        let list = self.scrolls;
        div().flex_none().w(Self::WIDTH).h_full().child(
            canvas(
                {
                    let list = list.clone();
                    move |track: Bounds<Pixels>, window, _| {
                        let viewport = list.viewport();
                        let max_offset = list.max_offset();
                        let offset = list.offset();
                        thumb(track.size.height, viewport, max_offset, offset).map(
                            |(top, length)| {
                                let hitbox =
                                    window.insert_hitbox(track, HitboxBehavior::BlockMouse);
                                (hitbox, top, length, max_offset)
                            },
                        )
                    }
                },
                move |track, prepaint, window, cx| {
                    let Some((hitbox, top, length, max_offset)) = prepaint else {
                        return;
                    };
                    let dragging = drag.read(cx).grab.is_some();
                    let thumb_bounds: Bounds<Pixels> = bounds(
                        point(track.origin.x + THUMB_INSET, track.origin.y + top),
                        size(track.size.width - THUMB_INSET * 2., length),
                    );
                    let hot = dragging || hitbox.is_hovered(window);
                    window.paint_quad(
                        fill(
                            thumb_bounds,
                            if hot {
                                color::TEXT_DIM
                            } else {
                                color::DENIM_400
                            },
                        )
                        // `paint_quad` draws nothing for a radius past half
                        // the quad's size, unlike a div, so fit the pill to it.
                        .corner_radii(
                            Corners::all(radius::PILL).clamp_radii_for_quad_size(thumb_bounds.size),
                        ),
                    );
                    window.set_cursor_style(CursorStyle::Arrow, &hitbox);

                    let scroll_to = {
                        let list = list.clone();
                        move |thumb_top: Pixels| {
                            let offset =
                                offset_for(thumb_top, track.size.height, length, max_offset);
                            list.set_offset(offset);
                        }
                    };

                    window.on_mouse_event({
                        let drag = drag.clone();
                        let list = list.clone();
                        let scroll_to = scroll_to.clone();
                        let hitbox = hitbox.clone();
                        move |event: &MouseDownEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble
                                || event.button != MouseButton::Left
                                || !hitbox.is_hovered(window)
                            {
                                return;
                            }
                            let y = event.position.y - track.origin.y;
                            // On the thumb, hold it where it was grabbed; on
                            // the track, bring the thumb's middle there.
                            let grab = if y >= top && y <= top + length {
                                y - top
                            } else {
                                let grab = length / 2.;
                                scroll_to(y - grab);
                                grab
                            };
                            list.drag_started();
                            drag.update(cx, |drag, _| drag.grab = Some(grab));
                            window.refresh();
                            cx.stop_propagation();
                        }
                    });
                    window.on_mouse_event({
                        let drag = drag.clone();
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            match drag.read(cx).grab {
                                Some(grab) if event.dragging() => {
                                    scroll_to(event.position.y - track.origin.y - grab);
                                    window.refresh();
                                }
                                // Light or dim the thumb as the pointer comes and goes.
                                _ if hitbox.is_hovered(window) != hot => window.refresh(),
                                _ => {}
                            }
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || drag.read(cx).grab.is_none() {
                            return;
                        }
                        list.drag_ended();
                        drag.update(cx, |drag, _| drag.grab = None);
                        window.refresh();
                    });
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_thumb_when_everything_fits() {
        assert_eq!(thumb(px(400.), px(400.), px(0.), px(0.)), None);
    }

    #[test]
    fn thumb_is_as_long_as_the_share_in_view() {
        // A quarter of the content in view: a quarter of the track.
        assert_eq!(
            thumb(px(400.), px(400.), px(1200.), px(0.)),
            Some((px(0.), px(100.)))
        );
    }

    #[test]
    fn thumb_reaches_the_end_of_the_track_at_the_end() {
        assert_eq!(
            thumb(px(400.), px(400.), px(1200.), px(1200.)),
            Some((px(300.), px(100.)))
        );
        assert_eq!(
            thumb(px(400.), px(400.), px(1200.), px(600.)),
            Some((px(150.), px(100.)))
        );
    }

    #[test]
    fn thumb_never_gets_too_short_to_grab() {
        let (_, length) = thumb(px(400.), px(400.), px(400_000.), px(0.)).unwrap();
        assert_eq!(length, MIN_THUMB);
    }

    #[test]
    fn dragging_the_thumb_scrolls_in_proportion() {
        assert_eq!(
            offset_for(px(150.), px(400.), px(100.), px(1200.)),
            px(600.)
        );
        // Past either end, the list stops at that end.
        assert_eq!(offset_for(px(-20.), px(400.), px(100.), px(1200.)), px(0.));
        assert_eq!(
            offset_for(px(390.), px(400.), px(100.), px(1200.)),
            px(1200.)
        );
    }
}
