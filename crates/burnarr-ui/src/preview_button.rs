use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    button::glow_shadow,
    tokens::{color, glow, radius, size},
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Where a preview button's track is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewLook {
    /// Not previewing: a `denim-300` ring with ▶, cyan while lit.
    #[default]
    Rest,
    /// Sound is coming out: magenta with the glow, and ❚❚.
    Playing,
    /// Paused partway: a magenta ring with ▶ and no glow.
    Paused,
}

/// The round button that previews a track (`.preview-btn` in
/// `components.css`): a 40px ring in a 44px target. See "Track list and
/// rows" in `docs/design/components.md`.
///
/// It sits inside a row that selects and drags on its own clicks: pressing
/// the button reaches neither. It takes no focus, so it isn't in the Tab
/// order; the row's keyboard shortcut does what it does.
#[derive(IntoElement)]
pub struct PreviewButton {
    id: ElementId,
    label: SharedString,
    look: PreviewLook,
    lit: bool,
    lit_with: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl PreviewButton {
    /// `label` is the accessible name: "Preview Neon Highway", or "Pause
    /// preview" while playing.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            look: PreviewLook::Rest,
            lit: false,
            lit_with: None,
            on_click: None,
        }
    }

    pub fn look(mut self, look: PreviewLook) -> Self {
        self.look = look;
        self
    }

    /// At rest, cyan instead of `denim-300`: its row is selected.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// At rest, cyan while the element with GPUI group `group` (its row) is
    /// hovered.
    pub fn lit_with(mut self, group: impl Into<SharedString>) -> Self {
        self.lit_with = Some(group.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for PreviewButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (tint, icon) = match self.look {
            PreviewLook::Rest if self.lit => (color::NEON_CYAN, Icon::Play),
            PreviewLook::Rest => (color::DENIM_300, Icon::Play),
            PreviewLook::Playing => (color::NEON_PLAY, Icon::Pause),
            PreviewLook::Paused => (color::NEON_PLAY, Icon::Play),
        };
        let hover_lit = self.lit_with.filter(|_| self.look == PreviewLook::Rest);
        let selector = self.id.to_string();
        let ring = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(RING))
            .rounded(radius::PILL)
            .border_2()
            .border_color(tint)
            .when(self.look == PreviewLook::Playing, |el| {
                el.shadow(vec![glow_shadow(color::NEON_PLAY_GLOW, glow::HOT_BLUR)])
            })
            .when_some(hover_lit.clone(), |el, group| {
                el.group_hover(group, |style| style.border_color(color::NEON_CYAN))
            })
            .child(
                svg()
                    .path(icon.path())
                    .size(px(16.))
                    .text_color(tint)
                    .when_some(hover_lit, |el, group| {
                        el.group_hover(group, |style| style.text_color(color::NEON_CYAN))
                    }),
            );
        // The whole 44px target takes the press, not only the ring.
        div()
            .id(self.id)
            // Tests find the button by its id.
            .debug_selector(|| selector)
            .role(gpui::Role::Button)
            .aria_label(self.label)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::TARGET_MIN)
            .rounded(radius::PILL)
            .cursor_pointer()
            .child(ring)
            // The row under it never hears the press, so it neither
            // selects, opens on a double-click, nor starts a drag.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(self.on_click, |el, handler| el.on_click(handler))
    }
}

/// The ring's diameter, inside the [`size::TARGET_MIN`] target.
const RING: f32 = 40.;
