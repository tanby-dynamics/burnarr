//! The three bundled families. All are SIL Open Font License; the licence
//! texts sit beside the font files in `assets/fonts/`.

use std::{borrow::Cow, sync::OnceLock};

use gpui::{App, FontWeight};

use crate::tokens::font;

/// A bundled font file: its family, weight and bytes.
pub(crate) struct Face {
    pub family: &'static str,
    pub weight: f32,
    pub bytes: &'static [u8],
}

pub(crate) const FACES: &[Face] = &[
    Face {
        family: font::DISPLAY,
        weight: 400.,
        bytes: include_bytes!("../assets/fonts/Audiowide-Regular.ttf"),
    },
    Face {
        family: font::UI,
        weight: 400.,
        bytes: include_bytes!("../assets/fonts/ChakraPetch-Regular.ttf"),
    },
    Face {
        family: font::UI,
        weight: 500.,
        bytes: include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf"),
    },
    Face {
        family: font::UI,
        weight: 600.,
        bytes: include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf"),
    },
    Face {
        family: font::UI,
        weight: 700.,
        bytes: include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf"),
    },
    Face {
        family: font::READOUT,
        weight: 400.,
        bytes: include_bytes!("../assets/fonts/VT323-Regular.ttf"),
    },
];

pub(crate) fn load(cx: &mut App) -> gpui::Result<()> {
    cx.text_system()
        .add_fonts(FACES.iter().map(|face| Cow::Borrowed(face.bytes)).collect())
}

/// The bundled face closest to `weight` in `family`, parsed for CPU
/// rasterising. `None` if the family is not bundled.
pub(crate) fn rasterizer(family: &str, weight: FontWeight) -> Option<&'static fontdue::Font> {
    static PARSED: OnceLock<Vec<Option<fontdue::Font>>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| {
        FACES
            .iter()
            .map(|face| fontdue::Font::from_bytes(face.bytes, Default::default()).ok())
            .collect()
    });
    FACES
        .iter()
        .zip(parsed)
        .filter(|(face, _)| face.family == family)
        .min_by(|(a, _), (b, _)| {
            (a.weight - weight.0)
                .abs()
                .total_cmp(&(b.weight - weight.0).abs())
        })
        .and_then(|(_, font)| font.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_are_truetype() {
        for face in FACES {
            assert_eq!(
                &face.bytes[..4],
                &[0, 1, 0, 0],
                "{} {} is not a TrueType font",
                face.family,
                face.weight
            );
        }
    }

    #[test]
    fn every_face_parses_for_rasterising() {
        for face in FACES {
            assert!(
                rasterizer(face.family, FontWeight(face.weight)).is_some(),
                "{} {}",
                face.family,
                face.weight
            );
        }
    }

    #[test]
    fn picks_the_nearest_bundled_weight() {
        let semibold = rasterizer(font::UI, FontWeight(600.)).unwrap();
        let near = rasterizer(font::UI, FontWeight(620.)).unwrap();
        assert!(std::ptr::eq(semibold, near));
        assert!(rasterizer("Comic Sans MS", FontWeight(400.)).is_none());
    }
}
