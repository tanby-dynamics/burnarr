use gpui::{
    App, IntoElement, ParentElement, RenderOnce, Rgba, SharedString, Styled, Window, div, px,
};

use crate::tokens::{color, radius, typography};
use crate::{TrackedText, TypeStyle};

/// A badge's signal (`.badge--ok` and the rest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Ok,
    Warn,
    /// Neutral absence, such as "NO DISC".
    Muted,
    Error,
    Play,
    Burn,
}

impl BadgeTone {
    /// The text colour and the border colour.
    fn colors(self) -> (Rgba, Rgba) {
        match self {
            BadgeTone::Ok => (color::NEON_OK, color::NEON_OK),
            BadgeTone::Warn => (color::NEON_WARN, color::NEON_WARN),
            BadgeTone::Muted => (color::TEXT_MUTED, color::TEXT_DIM),
            BadgeTone::Error => (color::NEON_ERROR, color::NEON_ERROR),
            BadgeTone::Play => (color::NEON_PLAY, color::NEON_PLAY),
            BadgeTone::Burn => (color::NEON_BURN, color::NEON_BURN),
        }
    }
}

/// `.badge`: a pill stating one thing's status ("READY"). It reports and
/// is never clickable. See "Badges" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Badge {
    label: SharedString,
    tone: BadgeTone,
}

impl Badge {
    /// `label` is shown in capitals.
    pub fn new(label: impl Into<SharedString>, tone: BadgeTone) -> Self {
        Self {
            label: label.into(),
            tone,
        }
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (text, border) = self.tone.colors();
        let style = TypeStyle {
            size: px(11.),
            line_height: 1.,
            ..typography::LABEL
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .px(px(11.))
            .py(px(5.))
            .border_1()
            .border_color(border)
            .rounded(radius::PILL)
            .child(TrackedText::new(self.label.to_uppercase(), style).color(text))
    }
}
