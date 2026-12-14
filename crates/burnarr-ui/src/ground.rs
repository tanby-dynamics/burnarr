use gpui::{
    App, Bounds, ContentMask, IntoElement, ParentElement, PathBuilder, Pixels, Point, RenderOnce,
    Styled, Window, canvas, div, point, px,
};

use crate::{
    Twill,
    tokens::color::{self, twill},
};

/// The denim ground: `denim-700` under two sets of twill lines.
///
/// The window background only; put dense content in a panel or well on top.
#[derive(IntoElement, Default)]
pub struct Ground {
    children: Vec<gpui::AnyElement>,
}

impl Ground {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for Ground {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Ground {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .bg(color::DENIM_700)
            .child(
                canvas(
                    |_, _, _| {},
                    |bounds, (), window, _| {
                        paint_twill(bounds, twill::LIGHT, window);
                        paint_twill(bounds, twill::DARK, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.children)
    }
}

/// Paints one set of twill lines across `bounds`, like the CSS
/// `repeating-linear-gradient` in `tokens.css`.
pub fn paint_twill(bounds: Bounds<Pixels>, twill: Twill, window: &mut Window) {
    let Some(path) = twill_stripes(bounds, twill)
        .into_iter()
        .fold(PathBuilder::fill(), |mut builder, [a, b, c, d]| {
            builder.move_to(a);
            builder.line_to(b);
            builder.line_to(c);
            builder.line_to(d);
            builder.close();
            builder
        })
        .build()
        .ok()
    else {
        return;
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.paint_path(path, twill.color)
    });
}

/// The corners of each line, as parallelograms that cover `bounds`.
fn twill_stripes(bounds: Bounds<Pixels>, twill: Twill) -> Vec<[Point<Pixels>; 4]> {
    let period = twill.period.as_f32();
    if period <= 0.0 {
        return Vec::new();
    }
    let theta = twill.angle_deg.to_radians();
    // CSS gradient direction (0deg points up, y grows downwards), and the
    // direction the lines run in, perpendicular to it.
    let across = (theta.sin(), -theta.cos());
    let along = (-across.1, across.0);
    let (w, h) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    let reach = (w * w + h * h).sqrt() / 2.0 + period;
    let centre = bounds.center();
    let at = |s: f32, t: f32| {
        centre
            + point(
                px(across.0 * s + along.0 * t),
                px(across.1 * s + along.1 * t),
            )
    };

    let width = twill.width.as_f32();
    let count = (2.0 * reach / period).ceil() as usize;
    (0..count)
        .map(|i| {
            let s = -reach + i as f32 * period;
            [
                at(s, -reach),
                at(s, reach),
                at(s + width, reach),
                at(s + width, -reach),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn bounds() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(120.), px(80.)))
    }

    #[test]
    fn stripes_cover_the_bounds_at_the_token_period() {
        let stripes = twill_stripes(bounds(), twill::LIGHT);
        let diagonal = (120f32 * 120. + 80. * 80.).sqrt();
        assert!(stripes.len() as f32 * twill::LIGHT.period.as_f32() >= diagonal);
    }

    #[test]
    fn stripes_are_one_line_width_thick() {
        let [a, _, _, d] = twill_stripes(bounds(), twill::DARK)[0];
        let thickness = ((d.x - a.x).as_f32().powi(2) + (d.y - a.y).as_f32().powi(2)).sqrt();
        assert!((thickness - twill::DARK.width.as_f32()).abs() < 1e-3);
    }

    #[test]
    fn zero_period_draws_nothing() {
        let flat = Twill {
            period: px(0.),
            ..twill::LIGHT
        };
        assert!(twill_stripes(bounds(), flat).is_empty());
    }
}
