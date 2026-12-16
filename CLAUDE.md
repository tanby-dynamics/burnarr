# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

burnarr is a CD burner: a Rust desktop app on [GPUI](https://gpui.rs) 0.3 (crates.io). Windows is the only target for now; cross-platform is the long-term intent, so keep platform-specific code behind `cfg`. So far the main window adds tracks (Add tracks…, Ctrl+O) and shows their titles and lengths; there is no burning logic yet.

## Commands

The toolchain is pinned in `rust-toolchain.toml`. Building needs the MSVC C++ build tools and a Windows SDK (Visual Studio "MSVC x64/x86 build tools" and "Windows 11 SDK" components).

- Run the app: `cargo run`
- Build: `cargo build`
- Format check: `cargo fmt --all --check`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Test everything: `cargo test --workspace`
- Run a single test: `cargo test -p burnarr-ui <name substring>`, for example `cargo test -p burnarr-ui ground::tests::stripes_are_one_line_width_thick`
- Hardware burn checklist (manual, real drive): `docs/testing/hardware-burn-checklist.md`. Its fixtures: `cargo run --release -p burnarr-audio --example fixtures` (into the gitignored `hardware-fixtures/`); its drive readings: `cargo run -p burnarr-burn --example disc-info -- status|toc <letter>`
- Type specimen, every tracked or glowing text role in GPUI, for comparing with `docs/design/reference.html`: `cargo run -p burnarr-ui --example specimen`
- Check real drives by hand (Windows): what IMAPI2 reads and the status burnarr maps it to: `cargo run -p burnarr-burn --example disc-info -- status [letter]`

## Architecture

A Cargo workspace under `crates/`:

- `burnarr`: the binary. It opens windows and owns app state. `main_window.rs` reaches the file system only through `TrackIo` (file dialog, track reads), which `track_io.rs` implements with `rfd` and `burnarr-audio` and tests replace with fakes. Its `build.rs` (logic in `build/notices.rs`) generates the About dialog's licence notices: it runs `cargo metadata` for the shipped (normal, non-workspace) dependencies and reads each crate's licence files, plus `LICENSE` and the fonts' OFL files, so a new dependency appears there with no extra tool installed.
- `burnarr-project`: the project model, pure and GPUI-free: tracks in order, each track's read state (Reading / Ready / Error), titles and lengths.
- `burnarr-audio`: reads audio files (Symphonia for exact frame counts, lofty for titles) and decodes them to CD audio (`CdAudio`), GPUI-free. Its probe tests use committed fixtures made by `crates/burnarr-audio/tests/fixtures/make-fixtures.ps1` (needs ffmpeg).
- `burnarr-burn`: burning, GPUI-free. The drive seam (`DriveList`, `Drive`), the always-compiled scriptable `FakeDrive` that records what it was asked to write, and `BurnJob::start(drive, snapshot, sink) -> BurnHandle`, which converts every track into a per-burn cache under `%TEMP%\burnarr` and then writes, on its own thread, reporting `BurnEvent`s to the sink. The handle owns the cache: dropping it waits for the burn and deletes the cache. The binary's `BurnDialog` holds the handle while it's open. Debug builds burn to a fake drive E: when run with `BURNARR_FAKE_DRIVE=1`; otherwise, on Windows, `burnarr_burn::drives()` lists real drives through IMAPI2 (`#[cfg(windows)] pub mod imapi`: status mapping in `imapi/status.rs`, every COM call on one multithreaded-apartment thread, `ComThread`). Writing through IMAPI2 is not built yet.
- `burnarr-ui`: the design system for GPUI: tokens, fonts, icons and components (`Ground`, `TitleBar`, `WindowFrame`, `TrackedText`, `Button`, `Dialog`, `ModalOverlay`). `burnarr_ui::init` also makes every `window.prompt(..)` draw as a Burnarr dialog, so use `window.prompt` for simple questions and confirms. Use `TrackedText` for any text whose CSS has `letter-spacing` or `text-shadow` (labels, the wordmark, display titles, readouts), because GPUI's own text supports neither. It must never depend on burning or disc logic. Future engine crates must not depend on GPUI.

The design system lives in `docs/design/` and is the source of truth. `crates/burnarr-ui/build.rs` (logic in `build/codegen.rs`) generates `burnarr_ui::tokens` from `docs/design/tokens.json`, and `burnarr_ui::Icon` from the `<symbol>` sprite in `docs/design/reference.html`. Use tokens, never raw hex or font names; to change a value, edit `tokens.css` and `tokens.json` together, as `docs/design/README.md` says. A missing or malformed token fails the build. Fonts (Audiowide, Chakra Petch and VT323, all OFL) are bundled in `crates/burnarr-ui/assets/fonts/` and registered by `burnarr_ui::init`. Why it is built this way: `docs/adr/0001-gpui-without-component-library.md`.

Burnarr draws its own title bar. Window dragging, maximising, snap layouts and the min/max/close buttons work through GPUI's `WindowControlArea`, which the Windows backend maps to native hit tests, so those buttons need no click handlers.

## Design system

Designing or building any UI (screen, dialog, component, copy): read `docs/design/README.md` first. It holds the rules, the step-by-step for new UIs, and pointers to the tokens, component CSS, live reference page and pattern docs.

## Vendored skills

`.claude/skills/` and `.agents/skills/` hold skills installed from `mattpocock/skills`, pinned by commit and hash in `skills-lock.json`. They are third-party: change them by updating the upstream pin, and keep project-specific guidance in this file instead of editing the skill files, since local edits break the lock hashes.

## Agent skills

### Issue tracker

Issues live in GitHub Issues for `tanby-dynamics/burnarr`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`), all created on GitHub. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, created as needed. See `docs/agents/domain.md`.
