//! Single-line text in a design-system type role, with the two things GPUI's
//! own text cannot do: letter spacing and glow (CSS `text-shadow`).

use std::{collections::HashMap, sync::Arc};

use gpui::{
    App, Bounds, Corners, Element, ElementId, FontId, GlobalElementId, GlyphId, Hsla,
    InspectorElementId, LayoutId, Pixels, RenderImage, Rgba, ShapedLine, SharedString, Style,
    TextRun, Window, font, point, px, size,
};
use image::{Frame, RgbaImage};

use crate::{TypeStyle, fonts};

/// Light around text, in a signal colour: the CSS `text-shadow: 0 0 <blur> <color>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub color: Rgba,
    /// The CSS blur radius. The Gaussian's standard deviation is half this.
    pub blur: Pixels,
}

/// One line of text set in a [`TypeStyle`], with its letter spacing applied
/// and an optional [`Glow`] behind it.
///
/// Use it for labels (which are tracked), the wordmark, display titles and
/// readouts (which glow). Plain body text can stay a `div`.
pub struct TrackedText {
    text: SharedString,
    style: TypeStyle,
    color: Hsla,
    glow: Option<Glow>,
}

impl TrackedText {
    pub fn new(text: impl Into<SharedString>, style: TypeStyle) -> Self {
        Self {
            text: text.into(),
            style,
            color: crate::tokens::color::TEXT_PRIMARY.into(),
            glow: None,
        }
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = color.into();
        self
    }

    pub fn glow(mut self, color: Rgba, blur: Pixels) -> Self {
        self.glow = Some(Glow { color, blur });
        self
    }

    fn display_text(&self) -> SharedString {
        if self.style.uppercase {
            self.text.to_uppercase().into()
        } else {
            self.text.clone()
        }
    }

    fn tracking(&self) -> Pixels {
        self.style.size * self.style.letter_spacing_em
    }

    fn line_height(&self) -> Pixels {
        self.style.size * self.style.line_height
    }
}

/// A glyph ready to paint: where it sits relative to the element's origin.
#[derive(Clone, Copy, Debug)]
struct Placed {
    font_id: FontId,
    glyph_id: GlyphId,
    x: Pixels,
    is_emoji: bool,
}

pub struct Layout {
    line: ShapedLine,
    glyphs: Vec<Placed>,
}

impl Element for TrackedText {
    type RequestLayoutState = Layout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Layout) {
        let text = self.display_text();
        let run = TextRun {
            len: text.len(),
            font: gpui::Font {
                weight: self.style.weight,
                ..font(self.style.family)
            },
            color: self.color,
            ..Default::default()
        };
        let line = window
            .text_system()
            .shape_line(text, self.style.size, &[run], None);
        let glyphs = place_glyphs(&line, self.tracking());
        // CSS letter-spacing also follows the last character.
        let width = line.width + self.tracking() * glyphs.len() as f32;

        let style = Style {
            size: size(width.into(), self.line_height().into()),
            flex_shrink: 0.,
            ..Default::default()
        };
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, Layout { line, glyphs })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Layout,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Layout,
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let line = &layout.line;
        let baseline = (self.line_height() - (line.ascent + line.descent)) / 2. + line.ascent;

        if let Some(glow) = self.glow
            && let Some((image, image_bounds)) =
                self.glow_image(glow, &layout.glyphs, bounds, baseline, window, cx)
        {
            window
                .paint_image(
                    image_bounds,
                    image_bounds,
                    Corners::default(),
                    image,
                    0,
                    false,
                )
                .ok();
        }

        for glyph in &layout.glyphs {
            let origin = bounds.origin + point(glyph.x, baseline);
            let result = if glyph.is_emoji {
                window.paint_emoji(origin, glyph.font_id, glyph.glyph_id, self.style.size)
            } else {
                window.paint_glyph(
                    origin,
                    glyph.font_id,
                    glyph.glyph_id,
                    self.style.size,
                    self.color,
                )
            };
            result.ok();
        }
    }
}

impl TrackedText {
    /// The cached glow bitmap and where to paint it, rasterising it on first use.
    fn glow_image(
        &self,
        glow: Glow,
        glyphs: &[Placed],
        bounds: Bounds<Pixels>,
        baseline: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Arc<RenderImage>, Bounds<Pixels>)> {
        let scale = window.scale_factor();
        let key = GlowKey {
            text: self.display_text(),
            family: self.style.family,
            bits: [
                self.style.weight.0,
                self.style.size.as_f32(),
                self.tracking().as_f32(),
                baseline.as_f32(),
                glow.color.r,
                glow.color.g,
                glow.color.b,
                glow.color.a,
                glow.blur.as_f32(),
                scale,
            ]
            .map(f32::to_bits),
        };

        let cache = cx.default_global::<GlowCache>();
        let (image, pad) = match cache.images.get(&key) {
            Some(hit) => hit.clone(),
            None => {
                let rasterizer = fonts::rasterizer(self.style.family, self.style.weight)?;
                let glyphs: Vec<(u16, f32)> = glyphs
                    .iter()
                    .filter(|g| !g.is_emoji)
                    .filter_map(|g| Some((u16::try_from(g.glyph_id.0).ok()?, g.x.as_f32() * scale)))
                    .collect();
                let mask = GlowMask::render(
                    rasterizer,
                    &glyphs,
                    self.style.size.as_f32() * scale,
                    baseline.as_f32() * scale,
                    (bounds.size.width.as_f32() * scale).ceil() as usize,
                    (bounds.size.height.as_f32() * scale).ceil() as usize,
                    glow.blur.as_f32() / 2. * scale,
                );
                let pad = mask.pad as f32 / scale;
                let image = Arc::new(mask.into_image(glow.color));
                if cache.images.len() >= GlowCache::CAPACITY {
                    for (_, (old, _)) in cache.images.drain() {
                        window.drop_image(old).ok();
                    }
                }
                cache.images.insert(key, (image.clone(), pad));
                (image, pad)
            }
        };

        let image_size = image.size(0);
        let image_bounds = Bounds::new(
            bounds.origin - point(px(pad), px(pad)),
            size(
                px(image_size.width.0 as f32 / scale),
                px(image_size.height.0 as f32 / scale),
            ),
        );
        Some((image, image_bounds))
    }
}

fn place_glyphs(line: &ShapedLine, tracking: Pixels) -> Vec<Placed> {
    let mut placed = Vec::new();
    for run in &line.runs {
        for glyph in &run.glyphs {
            placed.push(Placed {
                font_id: run.font_id,
                glyph_id: glyph.id,
                x: glyph.position.x + tracking * placed.len() as f32,
                is_emoji: glyph.is_emoji,
            });
        }
    }
    placed
}

#[derive(PartialEq, Eq, Hash)]
struct GlowKey {
    text: SharedString,
    family: &'static str,
    bits: [u32; 10],
}

/// Glow bitmaps by text and style. Readouts change often, so the cache is
/// emptied (and the GPU copies dropped) when it fills up.
#[derive(Default)]
struct GlowCache {
    images: HashMap<GlowKey, (Arc<RenderImage>, f32)>,
}

impl GlowCache {
    const CAPACITY: usize = 256;
}

impl gpui::Global for GlowCache {}

/// A blurred coverage mask of some text, in device pixels, with `pad`
/// pixels of room on every side for the blur to spread into.
#[derive(Debug)]
pub(crate) struct GlowMask {
    pub width: usize,
    pub height: usize,
    pub pad: usize,
    pub alpha: Vec<f32>,
}

impl GlowMask {
    /// Rasterises `glyphs` (glyph index, x offset) on a baseline inside a
    /// `width` × `height` box, then blurs with standard deviation `sigma`.
    pub fn render(
        font: &fontdue::Font,
        glyphs: &[(u16, f32)],
        font_px: f32,
        baseline: f32,
        width: usize,
        height: usize,
        sigma: f32,
    ) -> Self {
        let pad = (sigma * 3.).ceil().max(0.) as usize;
        let (w, h) = (width + 2 * pad, height + 2 * pad);
        let mut alpha = vec![0f32; w * h];

        for &(index, x) in glyphs {
            let (metrics, coverage) = font.rasterize_indexed(index, font_px);
            let left = (pad as f32 + x).round() as i64 + metrics.xmin as i64;
            let top = (pad as f32 + baseline).round() as i64
                - (metrics.ymin as i64 + metrics.height as i64);
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let (px, py) = (left + col as i64, top + row as i64);
                    if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                        continue;
                    }
                    let c = coverage[row * metrics.width + col] as f32 / 255.;
                    let cell = &mut alpha[py as usize * w + px as usize];
                    *cell = cell.max(c);
                }
            }
        }

        gaussian_blur(&mut alpha, w, h, sigma);
        Self {
            width: w,
            height: h,
            pad,
            alpha,
        }
    }

    /// The mask tinted with `color`, as the straight-alpha BGRA GPUI expects.
    pub fn into_image(self, color: Rgba) -> RenderImage {
        let to8 = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        let mut buffer = RgbaImage::new(self.width as u32, self.height as u32);
        for (pixel, a) in buffer.pixels_mut().zip(self.alpha) {
            pixel.0 = [to8(color.b), to8(color.g), to8(color.r), to8(color.a * a)];
        }
        RenderImage::new([Frame::new(buffer)])
    }
}

/// Separable Gaussian blur, in place. Edges are treated as transparent.
fn gaussian_blur(data: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0. {
        return;
    }
    let radius = (sigma * 3.).ceil() as isize;
    let mut kernel: Vec<f32> = (-radius..=radius)
        .map(|i| (-(i * i) as f32 / (2. * sigma * sigma)).exp())
        .collect();
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|k| *k /= sum);

    let mut tmp = vec![0f32; data.len()];
    let pass = |src: &[f32], dst: &mut [f32], horizontal: bool| {
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.;
                for (k, weight) in kernel.iter().enumerate() {
                    let o = k as isize - radius;
                    let (sx, sy) = if horizontal {
                        (x as isize + o, y as isize)
                    } else {
                        (x as isize, y as isize + o)
                    };
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        acc += src[sy as usize * w + sx as usize] * weight;
                    }
                }
                dst[y * w + x] = acc;
            }
        }
    };
    pass(data, &mut tmp, true);
    pass(&tmp, data, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{color, font as family, typography};
    use gpui::FontWeight;

    #[test]
    fn blur_preserves_total_coverage() {
        let (w, h) = (21, 21);
        let mut data = vec![0f32; w * h];
        data[10 * w + 10] = 1.;
        gaussian_blur(&mut data, w, h, 2.);
        let total: f32 = data.iter().sum();
        assert!((total - 1.).abs() < 1e-3, "total {total}");
        assert!(data[10 * w + 10] < 0.1, "the peak spreads out");
        assert_eq!(data[10 * w + 11], data[10 * w + 9], "blur is symmetric");
    }

    #[test]
    fn zero_sigma_leaves_the_mask_alone() {
        let mut data = vec![0., 1., 0.];
        gaussian_blur(&mut data, 3, 1, 0.);
        assert_eq!(data, vec![0., 1., 0.]);
    }

    #[test]
    fn glow_mask_pads_for_the_blur_and_covers_the_glyphs() {
        let font = fonts::rasterizer(family::DISPLAY, FontWeight(400.)).unwrap();
        let b = font.lookup_glyph_index('B');
        let mask = GlowMask::render(font, &[(b, 0.)], 18., 16., 20, 20, 4.);
        assert_eq!(mask.pad, 12);
        assert_eq!((mask.width, mask.height), (44, 44));
        let centre = mask.alpha[(12 + 10) * mask.width + 12 + 6];
        assert!(
            centre > 0.2,
            "glow is strongest over the glyph, got {centre}"
        );
        assert!(mask.alpha[0] < 0.01, "and fades out by the padding's edge");
    }

    #[test]
    fn glow_image_is_bgra_in_the_glow_colour() {
        let mask = GlowMask {
            width: 1,
            height: 1,
            pad: 0,
            alpha: vec![0.5],
        };
        let image = mask.into_image(color::NEON_CYAN_GLOW);
        let bytes = image.as_bytes(0).unwrap();
        assert_eq!(bytes[0], 255, "blue first");
        assert_eq!(bytes[2], 46, "red third");
        assert_eq!(bytes[3], (0.45f32 * 0.5 * 255.).round() as u8);
    }

    #[test]
    fn labels_are_tracked_and_uppercased() {
        let label = TrackedText::new("Audio CD project", typography::LABEL);
        assert_eq!(label.display_text().as_ref(), "AUDIO CD PROJECT");
        assert!((label.tracking().as_f32() - 12. * 0.14).abs() < 1e-4);
        let body = TrackedText::new("Mixed Case", typography::BODY);
        assert_eq!(body.display_text().as_ref(), "Mixed Case");
        assert_eq!(body.tracking(), px(0.));
    }
}
