use gpui::{
    App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div,
    prelude::FluentBuilder, px, transparent_black,
};

use crate::tokens::{color, font, radius};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `.segmented`: two to four mutually exclusive modes, one pressed. See
/// "Form controls" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    label: SharedString,
    segments: Vec<Segment>,
}

struct Segment {
    id: SharedString,
    label: SharedString,
    pressed: bool,
    on_click: ClickHandler,
}

impl Segmented {
    /// `label` names the group for assistive technology ("Gap mode").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            segments: Vec::new(),
        }
    }

    /// Adds a mode. `pressed` marks the current one; clicking any segment,
    /// pressed or not, calls `on_click`. `id` is also its debug selector.
    pub fn segment(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        pressed: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.segments.push(Segment {
            id: id.into(),
            label: label.into(),
            pressed,
            on_click: Box::new(on_click),
        });
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.label)
            .flex()
            .flex_none()
            .p(px(3.))
            .gap(px(3.))
            .border_1()
            .border_color(color::DENIM_500)
            .rounded(radius::MD)
            .bg(color::DENIM_900)
            .children(self.segments.into_iter().map(|segment| {
                let selector = segment.id.clone();
                div()
                    .id(ElementId::Name(segment.id))
                    .debug_selector(move || selector.to_string())
                    .role(Role::Button)
                    .aria_toggled(if segment.pressed {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .flex()
                    .items_center()
                    .min_h(px(38.))
                    .px(px(16.))
                    .rounded(radius::SM)
                    // The pressed segment's inset 1px ring; unpressed ones
                    // keep a clear border so both are the same size.
                    .border_1()
                    .border_color(transparent_black())
                    .font_family(font::UI)
                    .text_size(px(14.))
                    .line_height(px(14.))
                    .font_weight(FontWeight(600.))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .map(|el| {
                        if segment.pressed {
                            el.bg(color::DENIM_600)
                                .border_color(color::NEON_CYAN)
                                .text_color(color::NEON_CYAN)
                        } else {
                            el.text_color(color::TEXT_MUTED)
                                .hover(|style| style.text_color(color::TEXT_PRIMARY))
                        }
                    })
                    .child(segment.label)
                    .on_click(segment.on_click)
            }))
    }
}
