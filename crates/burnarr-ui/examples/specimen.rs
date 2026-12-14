//! Type specimen: every text role that tracks or glows, on a panel, so the
//! GPUI rendering can be compared with `docs/design/reference.html`.
//!
//! `cargo run -p burnarr-ui --example specimen`

use burnarr_ui::{
    Assets, TrackedText, TypeStyle, WindowFrame,
    tokens::{color, glow, typography},
};
use gpui::{
    App, Bounds, Context, IntoElement, ParentElement, Render, Rgba, Styled, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgba, size,
};

struct Specimen;

fn row(label: &str, sample: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(24.))
        .child(
            div().w(px(160.)).child(
                TrackedText::new(label.to_string(), typography::SMALL).color(color::TEXT_DIM),
            ),
        )
        .child(sample)
}

fn glowing(text: &str, style: TypeStyle, fg: Rgba, halo: Rgba, blur: f32) -> TrackedText {
    TrackedText::new(text.to_string(), style)
        .color(fg)
        .glow(halo, px(blur))
}

impl Render for Specimen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // `.dialog__title--burn` uses a one-off 10px orange glow at .6.
        let burn_title_glow: Rgba = rgba(0xFF7A1A99);
        WindowFrame::new().document("Specimen").child(
            div().p(px(28.)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(22.))
                    .p(px(28.))
                    .bg(color::DENIM_800)
                    .border_1()
                    .border_color(color::DENIM_500)
                    .rounded(px(4.))
                    .child(row(
                        "label",
                        TrackedText::new("Audio CD project", typography::LABEL)
                            .color(color::TEXT_MUTED),
                    ))
                    .child(row(
                        "label, untracked",
                        TrackedText::new(
                            "Audio CD project",
                            TypeStyle {
                                letter_spacing_em: 0.,
                                ..typography::LABEL
                            },
                        )
                        .color(color::TEXT_MUTED),
                    ))
                    .child(row(
                        "display-md",
                        glowing(
                            "Burnarr",
                            typography::DISPLAY_MD,
                            color::NEON_CYAN,
                            color::NEON_CYAN_GLOW,
                            glow::SOFT_BLUR.as_f32(),
                        ),
                    ))
                    .child(row(
                        "dialog title, burn",
                        glowing(
                            "Burn disc",
                            typography::DISPLAY_MD,
                            color::BURN_TEXT,
                            burn_title_glow,
                            10.,
                        ),
                    ))
                    .child(row(
                        "readout, ok",
                        glowing(
                            "TRK 08 · 33:32",
                            typography::READOUT,
                            color::NEON_OK,
                            color::NEON_OK_GLOW,
                            glow::SOFT_BLUR.as_f32(),
                        ),
                    ))
                    .child(row(
                        "readout-lg, burn",
                        glowing(
                            "64%",
                            typography::READOUT_LG,
                            color::NEON_BURN,
                            color::NEON_BURN_GLOW,
                            glow::SOFT_BLUR.as_f32(),
                        ),
                    ))
                    .child(row(
                        "title, no glow",
                        TrackedText::new("Summer Drive Mix", typography::TITLE),
                    )),
            ),
        )
    }
}

fn main() {
    gpui_platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            burnarr_ui::init(cx).expect("design system fonts load");
            let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("burnarr specimen".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Specimen),
            )
            .detach();
            cx.activate(true);
        });
}
