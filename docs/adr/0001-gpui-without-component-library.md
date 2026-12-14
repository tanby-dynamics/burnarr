# GPUI with our own components, tokens generated from the design docs

burnarr's UI is Rust on [GPUI](https://gpui.rs) (from crates.io), with no component library. The Burnarr design system in `docs/design/` defines its own colours, surfaces, fonts and components, down to an app-drawn title bar. A library such as gpui-component brings its own look and theme model, and every component would have to be restyled against it. So `crates/burnarr-ui` builds the components itself. Its `build.rs` generates the token constants from `docs/design/tokens.json` and the `Icon` set from the sprite in `docs/design/reference.html`, so the app cannot drift from the docs, and a broken token fails the build.

## Considered Options

- **gpui-component with a Burnarr theme.** Rejected because its styling would fight the design. Its behaviour-heavy pieces (text input, virtual lists, menus) are tedious to write on raw GPUI, so we may still adopt them one component at a time. It pins its own GPUI version, so adopting it also means moving our GPUI pin to match.
- **GPUI from git.** Newer than the crates.io release, but builds are less reproducible. crates.io gpui 0.3.0 is recent enough.
- **Hand-copied or runtime-loaded tokens.** Hand-copied tokens drift from `tokens.json`, and runtime loading moves a typo from a build error to a startup failure.

## Consequences

- Designers can rename or remove a token in `tokens.json` and break the Rust build. That's intended: fix the call sites in the same change. A new top-level section in `tokens.json` needs `build/codegen.rs` taught to emit it.
- Where GPUI can't draw something the CSS can, `burnarr-ui` builds it on GPUI's lower-level paint API rather than dropping it or switching toolkits. GPUI 0.3 has neither letter spacing nor text glow, so `TrackedText` shapes the line with GPUI and paints each glyph with the tracking added. For glow, it rasterises the same bundled font on the CPU (fontdue), applies a Gaussian blur with σ = blur ÷ 2 (how browsers interpret a `text-shadow` blur), and paints the cached result as an image behind the text. Side by side with the CSS at 2× zoom, the two are hard to tell apart. A webview (Tauri) would get these effects for free, but it means a different architecture, and two text effects didn't justify that.
