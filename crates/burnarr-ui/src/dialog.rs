use gpui::{
    AnyElement, App, BoxShadow, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce,
    Rgba, SharedString, Styled, Window, div, point, prelude::FluentBuilder, px, svg,
};

use crate::{
    Icon,
    tokens::{color, radius, space, typography},
};

/// The colour of a [`Dialog`]'s title (`.dialog__title` and its modifiers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogTone {
    /// Cyan: most dialogs.
    #[default]
    Default,
    /// `--burn`: the Burn dialog only.
    Burn,
    /// `--danger`: destructive confirms.
    Danger,
}

impl DialogTone {
    fn color(self) -> Rgba {
        match self {
            DialogTone::Default => color::NEON_CYAN,
            DialogTone::Burn => color::BURN_TEXT,
            DialogTone::Danger => color::NEON_ERROR,
        }
    }

    fn icon_color(self) -> Rgba {
        match self {
            DialogTone::Burn => color::NEON_BURN,
            other => other.color(),
        }
    }
}

/// A dialog box (`.dialog` in `components.css`): header with an icon and
/// title, a body of groups, and a footer with a status line on the left and
/// the actions on the right. Put it in a [`crate::ModalOverlay`]. See
/// "Dialog" in `docs/design/components.md`.
#[derive(IntoElement)]
pub struct Dialog {
    title: SharedString,
    title_selector: Option<String>,
    icon: Option<Icon>,
    tone: DialogTone,
    max_width: Pixels,
    body: Vec<AnyElement>,
    status: Option<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Dialog {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            title_selector: None,
            icon: None,
            tone: DialogTone::Default,
            max_width: px(720.),
            body: Vec::new(),
            status: None,
            actions: Vec::new(),
        }
    }

    /// `.dialog--sm`: 480px wide at most, for prompts and confirms.
    pub fn small(mut self) -> Self {
        self.max_width = px(480.);
        self
    }

    /// `.dialog--md`: 560px wide at most, for prompts with three answers.
    pub fn medium(mut self) -> Self {
        self.max_width = px(560.);
        self
    }

    pub fn tone(mut self, tone: DialogTone) -> Self {
        self.tone = tone;
        self
    }

    /// An icon before the title, in the title's signal.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Names the title for tests (`debug_selector`).
    pub fn title_selector(mut self, selector: impl Into<String>) -> Self {
        self.title_selector = Some(selector.into());
        self
    }

    /// The footer's left side: the situation, or why the primary action is
    /// off.
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }

    /// A footer button. Add them left to right: secondary actions first,
    /// the primary action last.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

impl RenderOnce for Dialog {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tone = self.tone;
        let selector = self.title_selector;
        // `.dialog__title`. GPUI text can't glow and wrap at once, and a
        // prompt's question carries a project name of any length, so the
        // title wraps and goes without the glow.
        let title = typography::DISPLAY_MD
            .apply(div())
            .flex_1()
            .min_w_0()
            .text_color(tone.color())
            .when_some(selector, |el, selector| el.debug_selector(move || selector))
            .child(self.title);
        let header = div()
            .flex()
            .items_center()
            .gap(px(14.))
            // `.dialog__header`: 24px 28px 18px.
            .pt(space::S6)
            .px(px(28.))
            .pb(px(18.))
            .border_b_1()
            .border_color(color::DENIM_500)
            .when_some(self.icon, |el, icon| {
                el.child(
                    svg()
                        .path(icon.path())
                        .flex_none()
                        .size(px(30.))
                        .text_color(tone.icon_color()),
                )
            })
            .child(title);
        let footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space::S4)
            // `.dialog__footer`: 18px 28px 24px.
            .pt(px(18.))
            .px(px(28.))
            .pb(space::S6)
            .when(!self.body.is_empty(), |el| {
                el.border_t_1().border_color(color::DENIM_500)
            })
            .when_some(self.status, |el, status| {
                el.child(
                    typography::SMALL
                        .apply(div())
                        .text_color(color::TEXT_MUTED)
                        .child(status),
                )
            })
            .child(
                div()
                    .flex()
                    // Buttons too wide for one row wrap, never overflow.
                    .flex_wrap()
                    .justify_end()
                    .max_w_full()
                    .items_center()
                    .gap(space::S3)
                    .ml_auto()
                    .children(self.actions),
            );
        let has_body = !self.body.is_empty();
        div()
            .debug_selector(|| "dialog".into())
            .flex()
            .flex_col()
            .w_full()
            .max_w(self.max_width)
            .bg(color::DENIM_800)
            .border_1()
            .border_color(color::DENIM_400)
            .rounded(radius::LG)
            .shadow(vec![
                BoxShadow {
                    color: color::SHADOW_DIALOG.into(),
                    offset: point(px(0.), px(24.)),
                    blur_radius: px(60.),
                    spread_radius: px(0.),
                    inset: false,
                },
                BoxShadow {
                    color: Rgba {
                        a: 0.15,
                        ..color::NEON_CYAN
                    }
                    .into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                },
            ])
            .child(header)
            .when(has_body, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        // `.dialog__body`: 22px gaps, 22px 28px padding.
                        .gap(px(22.))
                        .py(px(22.))
                        .px(px(28.))
                        .children(self.body),
                )
            })
            .child(footer)
    }
}
