use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, WindowControlArea, div, prelude::FluentBuilder, px,
    svg,
};

use crate::{
    Icon, TrackedText, TypeStyle,
    tokens::{color, font, glow, size},
};

/// The title-bar wordmark (`.wordmark` in `components.css`): Audiowide at
/// 18px, the display face's minimum.
const WORDMARK: TypeStyle = TypeStyle {
    family: font::DISPLAY,
    size: px(18.),
    line_height: 1.,
    weight: FontWeight(400.),
    uppercase: false,
    letter_spacing_em: 0.,
};

/// Burnarr's own title bar: logo and wordmark, then the menu bar and the
/// window controls.
///
/// The bar is a drag area, so the platform handles moving, double-click to
/// maximise and (on Windows) snap layouts. See "Window controls" in
/// `docs/design/components.md`.
#[derive(IntoElement, Default)]
pub struct TitleBar {
    document: Option<SharedString>,
    menu_bar: Option<AnyElement>,
    close_disabled: bool,
}

impl TitleBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The open document's name, shown after the wordmark.
    pub fn document(mut self, name: impl Into<SharedString>) -> Self {
        self.document = Some(name.into());
        self
    }

    /// The menu bar ([`crate::MenuBar`]), drawn before the window controls.
    pub fn menu_bar(mut self, menu_bar: impl IntoElement) -> Self {
        self.menu_bar = Some(menu_bar.into_any_element());
        self
    }

    /// Turns the close button off (dimmed, no hover, does nothing), as while
    /// a cancelled burn waits for the drive. Alt+F4 and the taskbar are the
    /// window's should-close hook's to refuse.
    pub fn close_disabled(mut self, disabled: bool) -> Self {
        self.close_disabled = disabled;
        self
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let maximise = if window.is_maximized() {
            Icon::Restore
        } else {
            Icon::Maximize
        };

        div()
            .id("title-bar")
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(size::TARGET_MIN)
            .pl(px(20.))
            .bg(color::DENIM_900)
            .border_b_1()
            .border_color(color::DENIM_500)
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        svg()
                            .path(Icon::Logo.path())
                            .size(px(22.))
                            .flex_none()
                            .text_color(color::NEON_CYAN),
                    )
                    .child(
                        TrackedText::new("BURNARR", WORDMARK)
                            .color(color::NEON_CYAN)
                            .glow(color::NEON_CYAN_GLOW, glow::SOFT_BLUR),
                    )
                    .when_some(self.document, |el, name| {
                        el.child(
                            div()
                                .font_family(font::UI)
                                .text_size(px(14.))
                                .text_color(color::TEXT_MUTED)
                                .child(SharedString::from(format!("— {name}"))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h_full()
                    .children(self.menu_bar)
                    .child(
                        div()
                            .flex()
                            .h_full()
                            .child(control("minimize", Icon::Minimize, WindowControlArea::Min))
                            .child(control("maximize", maximise, WindowControlArea::Max))
                            .child(if self.close_disabled {
                                disabled_control("close-disabled", Icon::Close).into_any_element()
                            } else {
                                control("close", Icon::Close, WindowControlArea::Close)
                                    .into_any_element()
                            }),
                    ),
            )
    }
}

/// A window control, which the platform's hit test answers for (Windows:
/// `HTMINBUTTON`, `HTMAXBUTTON`, `HTCLOSE`), so it needs no click handler.
///
/// It must occlude: GPUI reports the first control area under the mouse in
/// paint order, and the bar's own `Drag` area is painted first, so without
/// it every button would hit-test as the caption and only drag the window.
fn control(id: &'static str, icon: Icon, area: WindowControlArea) -> impl IntoElement {
    div()
        .id(ElementId::Name(id.into()))
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .w(size::TARGET_MIN)
        .h_full()
        .occlude()
        .window_control_area(area)
        .hover(|style| style.bg(color::DENIM_600))
        .child(
            svg()
                .path(icon.path())
                .size(px(16.))
                .text_color(color::TEXT_MUTED)
                .group_hover(id, |style| style.text_color(color::TEXT_PRIMARY)),
        )
}

/// A window control that is off: dimmed, no hover, and outside the
/// platform's hit test so clicking it does nothing.
fn disabled_control(id: &'static str, icon: Icon) -> impl IntoElement {
    div()
        .id(ElementId::Name(id.into()))
        .debug_selector(move || id.into())
        .flex()
        .items_center()
        .justify_center()
        .w(size::TARGET_MIN)
        .h_full()
        .occlude()
        .child(
            svg()
                .path(icon.path())
                .size(px(16.))
                .text_color(color::DENIM_300),
        )
}
