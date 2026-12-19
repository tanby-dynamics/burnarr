use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window, WindowControlArea, div, prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon, TrackedText, TypeStyle,
    tokens::{color, font, glow, size, space, typography},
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
    version: Option<TitleBarVersion>,
    document: Option<SharedString>,
    unsaved: bool,
    document_button: Option<TitleBarButton>,
    menu_bar: Option<AnyElement>,
    close_disabled: bool,
}

impl TitleBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The app's version, shown straight after the wordmark. It never
    /// shortens.
    pub fn version(mut self, version: TitleBarVersion) -> Self {
        self.version = Some(version);
        self
    }

    /// The open document's name, shown after the wordmark and version, and
    /// shortened with an ellipsis when the bar is too narrow for it.
    pub fn document(mut self, name: impl Into<SharedString>) -> Self {
        self.document = Some(name.into());
        self
    }

    /// Shows " •" after the document's name: it has unsaved changes. It stays
    /// in view when the name is shortened.
    pub fn unsaved(mut self, unsaved: bool) -> Self {
        self.unsaved = unsaved;
        self
    }

    /// A button that acts on the document, after its name. It stays in view
    /// when the name is shortened.
    pub fn document_button(mut self, button: TitleBarButton) -> Self {
        self.document_button = Some(button);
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
            .gap(space::S4)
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
                    .h_full()
                    .min_w_0()
                    .child(
                        svg()
                            .path(Icon::Logo.path())
                            .size(px(22.))
                            .flex_none()
                            .text_color(color::NEON_CYAN),
                    )
                    .child(
                        div().flex_none().child(
                            TrackedText::new("BURNARR", WORDMARK)
                                .color(color::NEON_CYAN)
                                .glow(color::NEON_CYAN_GLOW, glow::SOFT_BLUR),
                        ),
                    )
                    .children(self.version)
                    .when_some(self.document, |el, name| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .h_full()
                                .min_w_0()
                                .font_family(font::UI)
                                .text_size(px(14.))
                                .text_color(color::TEXT_MUTED)
                                .child(
                                    div()
                                        .debug_selector(|| "document-name".into())
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(SharedString::from(format!("— {name}"))),
                                )
                                .when(self.unsaved, |el| {
                                    el.child(
                                        div()
                                            .debug_selector(|| "document-unsaved".into())
                                            .flex_none()
                                            .pl(px(4.))
                                            .child("•"),
                                    )
                                })
                                .children(self.document_button),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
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
    bar_button(id, icon, color::TEXT_MUTED, true).window_control_area(area)
}

/// A window control that is off: dimmed, no hover, and outside the
/// platform's hit test so clicking it does nothing.
fn disabled_control(id: &'static str, icon: Icon) -> impl IntoElement {
    bar_button(id, icon, color::DENIM_300, false)
}

/// What the window controls and [`TitleBarButton`] share: a borderless
/// button the full height of the bar, outside its drag area, that lights on
/// hover when `hovers`.
fn bar_button(id: &'static str, icon: Icon, tint: Rgba, hovers: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        // Tests find the button by its id.
        .debug_selector(move || id.into())
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(size::TARGET_MIN)
        .h_full()
        .occlude()
        .when(hovers, |el| el.hover(|style| style.bg(color::DENIM_600)))
        .child(
            svg()
                .path(icon.path())
                .size(px(16.))
                .text_color(tint)
                .when(hovers, |el| {
                    el.group_hover(id, |style| style.text_color(color::TEXT_PRIMARY))
                }),
        )
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button in the title bar that acts on the document, such as Save
/// (`.titlebar__btn` in `components.css`). It looks like the window controls.
/// See "Title-bar button" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct TitleBarButton {
    id: &'static str,
    icon: Icon,
    label: SharedString,
    inert: bool,
    on_click: Option<ClickHandler>,
}

impl TitleBarButton {
    /// `label` is the accessible name.
    pub fn new(id: &'static str, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            id,
            icon,
            label: label.into(),
            inert: false,
            on_click: None,
        }
    }

    /// While a modal is open the button looks the same but does nothing, as
    /// the menu bar does.
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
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

impl RenderOnce for TitleBarButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        bar_button(self.id, self.icon, color::TEXT_MUTED, !self.inert)
            .role(gpui::Role::Button)
            .aria_label(self.label)
            .when(!self.inert, |el| {
                el.cursor_pointer()
                    .when_some(self.on_click, |el, handler| el.on_click(handler))
            })
    }
}

/// The app's version in the title bar, after the wordmark, and what's known
/// about it (`.titlebar__version` in `components.css`). See "Title-bar
/// version" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct TitleBarVersion {
    version: SharedString,
    status: Option<VersionStatus>,
    inert: bool,
}

enum VersionStatus {
    Note(SharedString),
    Link(SharedString, ClickHandler),
}

impl TitleBarVersion {
    pub fn new(version: impl Into<SharedString>) -> Self {
        Self {
            version: version.into(),
            status: None,
            inert: false,
        }
    }

    /// A muted word after the version, such as "latest".
    pub fn note(mut self, text: impl Into<SharedString>) -> Self {
        self.status = Some(VersionStatus::Note(text.into()));
        self
    }

    /// A link after the version, such as "update available".
    pub fn link(
        mut self,
        text: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.status = Some(VersionStatus::Link(text.into(), Box::new(handler)));
        self
    }

    /// While a modal is open the link looks the same but does nothing, as
    /// [`TitleBarButton`]s do.
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }
}

impl RenderOnce for TitleBarVersion {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let selector = format!("title-bar-version: {}", self.version);
        typography::SMALL
            .apply(div())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h_full()
            .whitespace_nowrap()
            .font_family(font::UI)
            .text_color(color::TEXT_MUTED)
            .child(div().debug_selector(move || selector).child(self.version))
            .when_some(self.status, |el, status| match status {
                VersionStatus::Note(text) => {
                    let selector = format!("title-bar-version-note: {text}");
                    el.child(div().debug_selector(move || selector).child(text))
                }
                VersionStatus::Link(text, handler) => el.child(
                    // Occludes the bar's drag area, or a click would only
                    // drag the window (see `control`).
                    div()
                        .id("title-bar-version-link")
                        .debug_selector(|| "title-bar-version-link".into())
                        .role(gpui::Role::Link)
                        .aria_label(text.clone())
                        .flex()
                        .items_center()
                        .h_full()
                        .occlude()
                        .text_color(color::NEON_CYAN)
                        .when(!self.inert, |el| {
                            el.cursor_pointer()
                                .hover(|style| style.underline())
                                .on_click(handler)
                        })
                        .child(text),
                ),
            })
    }
}
