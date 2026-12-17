//! Draws the application icon, the one Windows shows on the taskbar, in
//! Alt+Tab and on the exe, from the title bar's logo (`i-logo` in
//! `docs/design/reference.html`) and the colour tokens in
//! `docs/design/tokens.json`.
//!
//! The logo is two stroked circles, so this draws them itself, antialiased by
//! supersampling, rather than pulling in an SVG renderer. They sit on a
//! rounded `denim-900` tile so the cyan reads on a light taskbar as well as a
//! dark one.
//!
//! Shared by `build.rs` (which writes the `.ico` into `OUT_DIR` and embeds it)
//! and the crate's unit tests (which exercise it directly).

use serde_json::Value;

/// The sizes Windows asks for across DPI scales: taskbar and title bar
/// (16–40), Alt+Tab and Explorer (48–256).
pub const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// How much of the tile the logo's outer edge spans.
const LOGO_SPAN: f32 = 0.8;
/// The tile's corner radius, as a share of its size.
const CORNER: f32 = 0.2;
/// The thinnest a ring may be drawn, in pixels, so it survives 16px.
const MIN_STROKE: f32 = 1.25;
/// Subsamples per pixel along each axis.
const SUPERSAMPLE: u32 = 4;

/// The logo as drawn in its symbol's own `viewBox` units.
#[derive(Debug, PartialEq)]
pub struct Logo {
    pub view: f32,
    pub stroke: f32,
    /// Centre x, centre y and radius of each circle.
    pub circles: Vec<(f32, f32, f32)>,
}

/// Reads `<symbol id="i-logo">` from the reference page's sprite.
pub fn logo(html: &str) -> Result<Logo, String> {
    let start = html
        .find(r#"<symbol id="i-logo""#)
        .ok_or("reference.html: no <symbol id=\"i-logo\">")?;
    let rest = &html[start..];
    let end = rest
        .find("</symbol>")
        .ok_or("reference.html: i-logo has no </symbol>")?;
    let symbol = &rest[..end];
    let open = &symbol[..symbol
        .find('>')
        .ok_or("reference.html: i-logo is unterminated")?];

    let view_box = attr(open, "viewBox").ok_or("i-logo: no viewBox")?;
    let view_box: Vec<f32> = view_box
        .split_whitespace()
        .map(|n| {
            n.parse()
                .map_err(|_| format!("i-logo: bad viewBox {view_box:?}"))
        })
        .collect::<Result<_, _>>()?;
    let [0., 0., width, height] = view_box[..] else {
        return Err(format!("i-logo: viewBox {view_box:?} is not 0 0 w h"));
    };
    if width != height {
        return Err("i-logo: viewBox is not square".into());
    }
    let stroke = number(open, "stroke-width")?;

    let mut circles = Vec::new();
    for tag in symbol.split('<').skip(1) {
        if tag.starts_with("circle ") {
            circles.push((number(tag, "cx")?, number(tag, "cy")?, number(tag, "r")?));
        } else if !tag.starts_with("symbol ") {
            return Err(format!(
                "i-logo: <{tag}> is not a circle; teach build/app_icon.rs to draw it"
            ));
        }
    }
    if circles.is_empty() {
        return Err("i-logo: no circles".into());
    }
    Ok(Logo {
        view: width,
        stroke,
        circles,
    })
}

/// A `#RRGGBB` colour token, such as `["denim", "900"]`.
pub fn colour(tokens: &str, path: &[&str]) -> Result<[u8; 3], String> {
    let json: Value = serde_json::from_str(tokens).map_err(|e| format!("tokens.json: {e}"))?;
    let mut node = &json["color"];
    for key in path {
        node = &node[key];
    }
    let name = path.join(".");
    let hex = node["value"]
        .as_str()
        .ok_or(format!("tokens.json: no color.{name}"))?;
    let digits = hex
        .strip_prefix('#')
        .filter(|d| d.len() == 6)
        .ok_or(format!("tokens.json: color.{name} {hex:?} is not #RRGGBB"))?;
    let byte = |i: usize| {
        u8::from_str_radix(&digits[i..i + 2], 16)
            .map_err(|_| format!("tokens.json: color.{name} {hex:?} is not #RRGGBB"))
    };
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// One square image, straight (not premultiplied) RGBA, top row first.
pub fn render(logo: &Logo, size: u32, tile: [u8; 3], ink: [u8; 3]) -> Vec<u8> {
    let s = size as f32;
    let scale = s * LOGO_SPAN / (logo.view + logo.stroke);
    let half_stroke = (logo.stroke * scale).max(MIN_STROKE) / 2.;
    let offset = (s - logo.view * scale) / 2.;
    let rings: Vec<(f32, f32, f32)> = logo
        .circles
        .iter()
        .map(|&(cx, cy, r)| (offset + cx * scale, offset + cy * scale, r * scale))
        .collect();
    let corner = s * CORNER;

    let n = SUPERSAMPLE;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut on_tile, mut on_ring) = (0u32, 0u32);
            for sy in 0..n {
                for sx in 0..n {
                    let x = px as f32 + (sx as f32 + 0.5) / n as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / n as f32;
                    if !in_rounded_square(x, y, s, corner) {
                        continue;
                    }
                    on_tile += 1;
                    let ring = rings
                        .iter()
                        .any(|&(cx, cy, r)| ((x - cx).hypot(y - cy) - r).abs() <= half_stroke);
                    if ring {
                        on_ring += 1;
                    }
                }
            }
            let alpha = on_tile as f32 / (n * n) as f32;
            let mix = if on_tile == 0 {
                0.
            } else {
                on_ring as f32 / on_tile as f32
            };
            for c in 0..3 {
                let v = tile[c] as f32 + (ink[c] as f32 - tile[c] as f32) * mix;
                rgba.push(v.round() as u8);
            }
            rgba.push((alpha * 255.).round() as u8);
        }
    }
    rgba
}

fn in_rounded_square(x: f32, y: f32, size: f32, radius: f32) -> bool {
    let nearest = |v: f32| v.clamp(radius, size - radius);
    (x - nearest(x)).hypot(y - nearest(y)) <= radius
}

/// An `.ico` holding each `(size, rgba)` image as a 32-bit DIB, which every
/// Windows version reads, 256px included.
pub fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes()); // reserved
    out.extend(1u16.to_le_bytes()); // type: icon
    out.extend((images.len() as u16).to_le_bytes());

    let dibs: Vec<Vec<u8>> = images.iter().map(|(size, rgba)| dib(*size, rgba)).collect();
    let mut offset = 6 + 16 * images.len() as u32;
    for ((size, _), dib) in images.iter().zip(&dibs) {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend([side, side, 0, 0]); // width, height, palette, reserved
        out.extend(1u16.to_le_bytes()); // colour planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((dib.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += dib.len() as u32;
    }
    for dib in dibs {
        out.extend(dib);
    }
    out
}

fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes()); // BITMAPINFOHEADER
    out.extend((size as i32).to_le_bytes());
    out.extend((size as i32 * 2).to_le_bytes()); // colour rows then mask rows
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]); // BI_RGB, image size, resolution, palette
    for row in (0..size).rev() {
        for px in 0..size {
            let i = ((row * size + px) * 4) as usize;
            out.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    // The AND mask: unused when there is alpha, but it must be there. Rows
    // are padded to 32 bits.
    let mask_row = size.div_ceil(32) * 4;
    out.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

fn number(tag: &str, name: &str) -> Result<f32, String> {
    let value = attr(tag, name).ok_or(format!("i-logo: <{tag}> has no {name}"))?;
    value
        .parse()
        .map_err(|_| format!("i-logo: {name}=\"{value}\" is not a number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGO: &str = r#"<defs><symbol id="i-x" viewBox="0 0 24 24"><path d="M0 0"/></symbol>
<symbol id="i-logo" viewBox="0 0 76 76" fill="none" stroke="currentColor" stroke-width="5"><circle cx="38" cy="38" r="34"/><circle cx="38" cy="38" r="9"/></symbol></defs>"#;

    #[test]
    fn reads_the_logo_circles() {
        assert_eq!(
            logo(LOGO).unwrap(),
            Logo {
                view: 76.,
                stroke: 5.,
                circles: vec![(38., 38., 34.), (38., 38., 9.)],
            }
        );
    }

    #[test]
    fn the_real_logo_parses() {
        let html = include_str!("../../../docs/design/reference.html");
        assert!(logo(html).is_ok());
    }

    #[test]
    fn a_logo_shape_it_cannot_draw_fails() {
        let html = LOGO.replace(r#"<circle cx="38" cy="38" r="9"/>"#, r#"<path d="M0 0"/>"#);
        assert!(logo(&html).unwrap_err().contains("not a circle"));
    }

    #[test]
    fn reads_colour_tokens() {
        let tokens = r##"{ "color": { "neon": { "cyan": { "value": "#2EF2FF" } } } }"##;
        assert_eq!(
            colour(tokens, &["neon", "cyan"]).unwrap(),
            [0x2E, 0xF2, 0xFF]
        );
        assert!(colour(tokens, &["neon", "burn"]).is_err());
    }

    #[test]
    fn corners_are_clear_and_the_ring_is_ink() {
        let logo = logo(LOGO).unwrap();
        let (tile, ink) = ([0, 0, 0], [255, 255, 255]);
        let size = 64;
        let image = render(&logo, size, tile, ink);
        let pixel = |x: u32, y: u32| &image[((y * size + x) * 4) as usize..][..4];
        assert_eq!(pixel(0, 0)[3], 0, "corner is transparent");
        assert_eq!(pixel(32, 1), [0, 0, 0, 255], "edge is tile");
        // The outer ring's radius, 34 of 81 units across 80% of 64px.
        let ring = 32 - (34. * 64. * 0.8 / 81.) as u32;
        assert_eq!(pixel(ring, 32), [255, 255, 255, 255], "ring is ink");
    }

    #[test]
    fn writes_an_ico_directory() {
        let images = vec![(16, vec![0; 16 * 16 * 4]), (256, vec![0; 256 * 256 * 4])];
        let ico = ico(&images);
        assert_eq!(&ico[..6], [0, 0, 1, 0, 2, 0]);
        assert_eq!(ico[6], 16, "16px entry");
        assert_eq!(ico[22], 0, "256px is written as 0");
        let first = u32::from_le_bytes(ico[18..22].try_into().unwrap());
        assert_eq!(first, 6 + 32);
        // 40-byte header, 16×16 BGRA, 16 mask rows of 4 bytes.
        let len = u32::from_le_bytes(ico[14..18].try_into().unwrap());
        assert_eq!(len, 40 + 16 * 16 * 4 + 16 * 4);
        assert_eq!(
            ico.len(),
            first as usize + len as usize + 40 + 256 * 256 * 4 + 256 * 32
        );
    }
}
