//! Burnarr's design system, for GPUI.
//!
//! The values come from `docs/design/` at build time: [`tokens`] from
//! `tokens.json` and [`Icon`] from the sprite in `reference.html`. Change the
//! design docs, not the generated code. See `docs/design/README.md` for what
//! each token is for and the rules every Burnarr UI follows.

mod alert;
mod assets;
mod badge;
mod burn_button;
mod button;
mod check;
mod choice;
mod deck;
mod dialog;
mod field;
mod focus_visible;
mod fonts;
mod ground;
mod icon_button;
mod menu;
mod meter;
mod modal;
mod preview_button;
mod prompt;
mod scrollbar;
mod scrubber;
mod segmented;
mod select;
mod text;
mod text_input;
mod title_bar;
mod window_frame;

// The build script's codegen, compiled again here so `cargo test` covers it.
#[cfg(test)]
#[path = "../build/codegen.rs"]
mod codegen;

use gpui::{App, BoxShadow, FontWeight, Pixels, Rgba, Styled, point, px, relative};

pub use alert::{Alert, AlertKind};
pub use assets::Assets;
pub use badge::{Badge, BadgeTone};
pub use burn_button::BurnButton;
pub use button::Button;
pub use check::Check;
pub use choice::Choice;
pub use deck::PreviewDeck;
pub use dialog::{Dialog, DialogTone};
pub use field::Field;
pub use focus_visible::shows_focus_ring;
pub use ground::{Ground, paint_twill};
pub use icon_button::{IconButton, ToolbarGroup};
pub use menu::{
    CloseMenu, ContextMenu, FocusMenuBar, MENU_CONTEXT, Menu, MenuBar, MenuEntry, MenuItem,
    MenuState, NextMenu, OpenMenu, PreviousMenu, RunItem, SelectNextItem, SelectPreviousItem,
    bind_menu_keys,
};
pub use meter::{Meter, MeterState, Progress, ProgressTone};
pub use modal::{
    Dismiss, FocusNextControl, FocusPreviousControl, MODAL_CONTEXT, ModalOverlay, bind_modal_keys,
};
pub use preview_button::{PreviewButton, PreviewLook};
pub use prompt::{AnswerStyle, Arrangement, PromptView, install_prompts};
pub use scrollbar::Scrollbar;
pub use scrubber::{
    SCRUBBER_CONTEXT, Scrubber, Seek, SeekBack, SeekEnd, SeekForward, SeekStart, bind_scrubber_keys,
};
pub use segmented::Segmented;
pub use select::ReadoutSelect;
pub use text::{Glow, TrackedText};
pub use text_input::{
    Submit, TEXT_INPUT_CONTEXT, TextInput, TextInputEvent, bind_text_input_keys, one_line,
};
pub use title_bar::{TitleBar, TitleBarButton, TitleBarVersion};
pub use window_frame::WindowFrame;

/// Design tokens generated from `docs/design/tokens.json`.
#[allow(missing_docs)]
pub mod tokens {
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}

mod icons {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}
pub use icons::Icon;

/// Registers the design system with the app: its bundled fonts, the keys a
/// modal, a menu, a text input and a scrubber use, the drawn prompt for
/// `window.prompt(..)`, and the watch on key presses the focus ring follows.
///
/// Call once at startup, before opening a window, alongside
/// `Application::with_assets(Assets)`.
pub fn init(cx: &mut App) -> gpui::Result<()> {
    fonts::load(cx)?;
    bind_modal_keys(cx);
    bind_menu_keys(cx);
    bind_text_input_keys(cx);
    bind_scrubber_keys(cx);
    install_prompts(cx);
    focus_visible::init(cx);
    Ok(())
}

/// A text role from the type scale, such as [`tokens::typography::BODY`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeStyle {
    pub family: &'static str,
    pub size: Pixels,
    /// Line height as a multiple of `size`.
    pub line_height: f32,
    pub weight: FontWeight,
    /// The role is set in capitals; callers uppercase the string.
    pub uppercase: bool,
    /// Tracking in em. GPUI has no letter spacing; [`TrackedText`] applies it.
    pub letter_spacing_em: f32,
}

impl TypeStyle {
    /// Applies the family, size, line height and weight to an element. This
    /// skips uppercase and letter spacing; use [`TrackedText`] for roles that
    /// have them.
    pub fn apply<E: Styled>(self, element: E) -> E {
        element
            .font_family(self.family)
            .text_size(self.size)
            .line_height(relative(self.line_height))
            .font_weight(self.weight)
    }
}

/// One set of twill lines in the denim ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twill {
    pub color: Rgba,
    /// Direction of the gradient the lines are drawn across, CSS-style:
    /// 0 points up, positive turns clockwise.
    pub angle_deg: f32,
    /// Line thickness, measured across the line.
    pub width: Pixels,
    /// Distance from one line to the next, measured across the lines.
    pub period: Pixels,
}

/// A drop shadow from the design system, such as [`tokens::shadow::MENU`]:
/// straight down by `offset_y`, blurred by `blur`, with no spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Rgba,
    pub offset_y: Pixels,
    pub blur: Pixels,
}

impl Shadow {
    /// The shadow as GPUI draws it: `element.shadow(shadow::MENU.boxes())`.
    pub fn boxes(self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.color.into(),
            offset: point(px(0.), self.offset_y),
            blur_radius: self.blur,
            spread_radius: px(0.),
            inset: false,
        }]
    }
}
