use gpui::{
    App, Bounds, BoxShadow, ContentMask, IntoElement, ParentElement, RenderOnce, Rgba, Styled,
    Window, canvas, div, fill, point, prelude::FluentBuilder, px, relative, size,
};

use crate::tokens::{color, glow, radius};

/// `.meter`: a segmented LCD bar, such as capacity against the disc. See
/// "Capacity meter" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Meter {
    fill: f32,
    state: MeterState,
    tick: Option<f32>,
}

/// The meter's signal colour (`data-state` in `components.css`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterState {
    /// Lime.
    Ok,
    /// Yellow.
    Warn,
    /// Red.
    Error,
}

impl MeterState {
    /// The signal colour, for the meter and the readout beside it.
    pub fn color(self) -> Rgba {
        match self {
            MeterState::Ok => color::NEON_OK,
            MeterState::Warn => color::NEON_WARN,
            MeterState::Error => color::NEON_ERROR,
        }
    }

    fn glow(self) -> Rgba {
        match self {
            MeterState::Ok => color::NEON_OK_GLOW,
            MeterState::Warn => color::NEON_WARN_GLOW,
            MeterState::Error => color::NEON_ERROR_GLOW,
        }
    }
}

/// `.meter__fill` segments: 8px lit, 3px dark.
const SEGMENT: f32 = 8.;
const SEGMENT_GAP: f32 = 3.;

impl Meter {
    /// A meter filled `fill` of the way (0 to 1; more is shown as full).
    pub fn new(fill: f32, state: MeterState) -> Self {
        Self {
            fill,
            state,
            tick: None,
        }
    }

    /// `.meter__tick`: a mark at `at` of the way along (0 to 1).
    pub fn tick(mut self, at: f32) -> Self {
        self.tick = Some(at);
        self
    }
}

impl RenderOnce for Meter {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (fill_ratio, state) = (self.fill, self.state);
        div()
            .relative()
            // `.meter`: 20px tall, 3px padding.
            .h(px(20.))
            .p(px(3.))
            .bg(color::DENIM_900)
            .border_1()
            .border_color(color::DENIM_500)
            .rounded(radius::SM)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        let lit = lit_segments(bounds.size.width.as_f32(), fill_ratio);
                        let Some(&(end_x, end_w)) = lit.last() else {
                            return;
                        };
                        // The fill's glow, around the lit run as one box. As
                        // with CSS box-shadow, none shows inside the box, so
                        // the gaps between segments stay dark.
                        let run =
                            Bounds::new(bounds.origin, size(px(end_x + end_w), bounds.size.height));
                        window.paint_drop_shadows(
                            run,
                            Default::default(),
                            &[BoxShadow {
                                color: state.glow().into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: glow::SOFT_BLUR,
                                spread_radius: px(0.),
                                inset: false,
                            }],
                        );
                        window.paint_quad(fill(run, color::DENIM_900));
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            for (x, w) in lit {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        bounds.origin + point(px(x), px(0.)),
                                        size(px(w), bounds.size.height),
                                    ),
                                    state.color(),
                                ));
                            }
                        });
                    },
                )
                .size_full(),
            )
            .when_some(self.tick, |el, at| {
                el.child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .bottom(px(-4.))
                        .left(relative(at.clamp(0., 1.)))
                        .w(px(2.))
                        .bg(color::TEXT_PRIMARY),
                )
            })
    }
}

/// The lit segments for a fill across `width`, as (x, width) pairs: whole
/// segments, rounding up, so the bar steps rather than glides; the last is
/// cut short at the meter's edge.
fn lit_segments(width: f32, fill: f32) -> Vec<(f32, f32)> {
    let reach = width * fill.clamp(0., 1.);
    let period = SEGMENT + SEGMENT_GAP;
    let count = (reach / period).ceil() as usize;
    (0..count)
        .map(|i| i as f32 * period)
        .take_while(|&x| x < width)
        .map(|x| (x, SEGMENT.min(width - x)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_meter_lights_no_segments() {
        assert!(lit_segments(200., 0.).is_empty());
    }

    #[test]
    fn the_fill_lights_whole_8px_segments_3px_apart_rounding_up() {
        // 30% of 100px is 30px: segments at 0, 11 and 22, the third partly
        // covered and lit in full.
        assert_eq!(lit_segments(100., 0.3), [(0., 8.), (11., 8.), (22., 8.)]);
        // Any fill at all lights one segment.
        assert_eq!(lit_segments(100., 0.001), [(0., 8.)]);
    }

    #[test]
    fn a_full_meter_ends_at_its_edge_cutting_the_last_segment_short() {
        let lit = lit_segments(100., 1.);
        assert_eq!(lit.len(), 10);
        assert_eq!(lit.last(), Some(&(99., 1.)));
        assert_eq!(lit_segments(100., 1.7), lit, "fill is clamped");
    }
}
