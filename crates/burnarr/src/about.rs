//! Help › About Burnarr…: the wordmark, the version, and the licence
//! notices of everything compiled into the app.

use burnarr_ui::{
    Button, Dialog, Icon, ModalOverlay, Scrollbar, TrackedText,
    tokens::{color, glow, radius, space, typography},
};
use gpui::{
    AnyElement, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, IntoElement,
    ListAlignment, ListState, Pixels, Render, Window, div, list, prelude::*, px, svg,
};

/// The About dialog closed, by Close or Escape.
pub struct Closed;

/// The About dialog. Its owner puts it beside the window's content, not
/// inside it, so the app's shortcuts are inert while it's open, and drops it
/// on [`Closed`].
pub struct AboutDialog {
    close: FocusHandle,
    notices: ListState,
}

impl AboutDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            close: cx.focus_handle(),
            // Measured up front, so the scrollbar's thumb is the right
            // length from the first frame.
            notices: ListState::new(NOTICES.len(), ListAlignment::Top, px(400.)).measure_all(),
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }
}

impl EventEmitter<Closed> for AboutDialog {}

impl Focusable for AboutDialog {
    /// Close takes the first focus.
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.close.clone()
    }
}

/// The well's height: as tall as the window allows around the rest of the
/// dialog, within reason.
fn well_height(window: &Window) -> Pixels {
    // The title bar, the scrim's padding and the dialog's other parts.
    let around = px(470.);
    (window.viewport_size().height - around).clamp(px(160.), px(440.))
}

impl Render for AboutDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        let brand = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .debug_selector(|| "about-wordmark".into())
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .child(
                        svg()
                            .path(Icon::Logo.path())
                            .flex_none()
                            .size(px(44.))
                            .text_color(color::NEON_CYAN),
                    )
                    .child(
                        TrackedText::new("BURNARR", typography::DISPLAY_XL)
                            .color(color::NEON_CYAN)
                            .glow(color::NEON_CYAN_GLOW, glow::SOFT_BLUR),
                    ),
            )
            .child(
                typography::SMALL
                    .apply(div())
                    .debug_selector({
                        let version = version.clone();
                        move || format!("about-version: {version}")
                    })
                    .text_color(color::TEXT_MUTED)
                    .child(version),
            );
        let well = div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(TrackedText::new("Licence notices", typography::LABEL).color(color::TEXT_MUTED))
            .child(
                // `.well--scroll`. Only the notices in view are painted.
                div()
                    .flex()
                    .gap(space::S2)
                    .h(well_height(window))
                    .bg(color::DENIM_900)
                    .border_1()
                    .border_color(color::DENIM_500)
                    .rounded(radius::MD)
                    .py(space::S3)
                    .pl(space::S4)
                    .pr(space::S1)
                    .child(
                        list(self.notices.clone(), |ix, _, _| notice(&NOTICES[ix]))
                            .flex_1()
                            .h_full(),
                    )
                    .child(Scrollbar::for_list(
                        "about-notices-scrollbar",
                        &self.notices,
                    )),
            );
        let dialog = Dialog::new("About Burnarr")
            .title_selector("about-title")
            .child(brand)
            .child(well)
            .action(
                div().debug_selector(|| "about-close".into()).child(
                    Button::primary("about-close", "Close")
                        .focus(&self.close)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.close(cx);
                            cx.stop_propagation();
                        })),
                ),
            );
        let view = cx.entity().downgrade();
        div()
            .debug_selector(|| "about-dialog".into())
            .absolute()
            .inset_0()
            .child(
                ModalOverlay::new("about")
                    .focus_order(vec![self.close.clone()])
                    .on_dismiss(move |_, cx| {
                        view.update(cx, |this, cx| this.close(cx)).ok();
                    })
                    .child(dialog),
            )
    }
}

/// One notice in the well: what it covers, its licence, where the source
/// is when the licence asks, then the text.
fn notice(notice: &'static Notice) -> AnyElement {
    div()
        .debug_selector(move || format!("about-notice: {}", notice.heading))
        .flex()
        .flex_col()
        .gap(space::S1)
        .pb(space::S6)
        .child(
            typography::ROW_TITLE
                .apply(div())
                .text_color(color::TEXT_PRIMARY)
                .child(notice.heading),
        )
        .when(!notice.licence.is_empty(), |el| {
            el.child(
                typography::SMALL
                    .apply(div())
                    .text_color(color::NEON_CYAN)
                    .child(notice.licence),
            )
        })
        .children(notice.source.iter().map(|source| {
            typography::SMALL
                .apply(div())
                .text_color(color::TEXT_BODY)
                .child(*source)
        }))
        .child(
            typography::SMALL
                .apply(div())
                .pt(space::S2)
                .text_color(color::TEXT_MUTED)
                .child(notice.text),
        )
        .into_any_element()
}

/// One licence notice: the crates or files it covers, their licence, where
/// their source is when the licence asks for that, and the licence text.
#[derive(Debug)]
pub struct Notice {
    pub heading: &'static str,
    pub licence: &'static str,
    pub source: &'static [&'static str],
    pub text: &'static str,
}

// `NOTICES`, generated by `build.rs` from the dependency tree: Burnarr's
// licence, the fonts' OFL, then every dependency, MPL (Symphonia) first.
include!(concat!(env!("OUT_DIR"), "/notices.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(heading_part: &str) -> &'static Notice {
        NOTICES
            .iter()
            .find(|n| n.heading.contains(heading_part))
            .unwrap_or_else(|| panic!("no notice for {heading_part}"))
    }

    #[test]
    fn burnarrs_licence_comes_first() {
        assert_eq!(NOTICES[0].heading, "Burnarr");
        assert_eq!(NOTICES[0].licence, "MIT");
        assert!(NOTICES[0].text.starts_with("MIT License"));
    }

    #[test]
    fn each_bundled_font_has_its_ofl() {
        for family in ["Audiowide", "Chakra Petch", "VT323"] {
            let font = notice(&format!("{family} font"));
            assert_eq!(font.licence, "OFL-1.1");
            assert!(font.text.contains("SIL OPEN FONT LICENSE"), "{family}");
        }
    }

    #[test]
    fn symphonia_says_where_its_source_is() {
        let symphonia = notice("symphonia-core");
        assert_eq!(symphonia.licence, "MPL-2.0");
        assert!(symphonia.text.contains("Mozilla Public License"));
        assert!(symphonia.source.iter().any(|s| s.contains("symphonia-core")
            && s.contains("https://github.com/pdeljanov/Symphonia")));
    }

    #[test]
    fn dependencies_come_from_the_tree() {
        // Direct and transitive dependencies, without hand-editing a list.
        for name in ["gpui ", "rfd ", "lofty ", "serde "] {
            notice(name);
        }
        // A build-only dependency isn't shipped.
        assert!(
            !NOTICES.iter().any(|n| n.heading.contains("cc ")
                && n.heading.split(", ").any(|c| c.starts_with("cc ")))
        );
    }
}
