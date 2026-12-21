# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project state

burnarr is a CD burner: a Rust desktop app on [GPUI](https://gpui.rs) 0.3 (crates.io). Windows is the only target for now; cross-platform is the long-term intent, so keep platform-specific code behind `cfg`. The MVP (spec: GitHub issue #18) is built: a project of tracks saved as `.burn` files, a capacity meter, and a Burn dialog that converts every track and burns an audio CD disc-at-once through IMAPI2 (`docs/adr/0002-burn-disc-at-once-through-imapi2.md`).

## Commands

The toolchain is pinned in `rust-toolchain.toml`. Building needs the MSVC C++ build tools and a Windows SDK (Visual Studio "MSVC x64/x86 build tools" and "Windows 11 SDK" components).

- Run the app: `cargo run`. To burn without a real disc, run a debug build with `BURNARR_FAKE_DRIVE=1`: the Burn dialog then offers one fake drive, E:, that "writes" in about half a minute. Debug builds check for Updates at startup only when run with `BURNARR_FAKE_UPDATE=<version>` (for example `9.9.9`), which also fakes a Release with that version; Check now in Settings asks the real GitHub API unless it is set.
- Before committing, all must pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. CI (`.github/workflows/ci.yml`) runs the same three gates on `windows-latest` for every PR and every push to `main`.
- Run a single test: `cargo test -p <crate> <name substring>`, for example `cargo test -p burnarr-ui ground::tests::stripes_are_one_line_width_thick`
- Examples:
  - `cargo run -p burnarr-ui --example specimen`: every tracked or glowing text role in GPUI, for comparing with `docs/design/reference.html`.
  - `cargo run -p burnarr-burn --example disc-info -- status [letter]`, `-- toc <letter>` or `-- cdtext <letter>` (Windows): what IMAPI2 reads from real drives and the status burnarr maps it to (and the subcode types it takes, which say whether it can write CD-Text), a burned disc's track starts, or the disc's and each track's title and artist in its CD-Text (or that it has none). Run `cdtext` only on a drive known to read CD-Text: it can hang others.
  - `cargo run -p burnarr-update --example latest -- [running version]`: asks the real GitHub API, as Check now does, and prints what Burnarr would say.
  - `cargo run -p burnarr-preview --example play -- <file> [seek seconds]`: previews a file through the real audio output, pausing for a second halfway, and prints its state and position until it ends.
  - `cargo run --release -p burnarr-audio --example fixtures`: the hardware checklist's audio and projects, into the gitignored `hardware-fixtures/`.
- Hardware burn checklist (manual, a real drive and discs): `docs/testing/hardware-burn-checklist.md`. Its smoke steps are due on any PR touching `burnarr-burn`'s `imapi` module, `burnarr-audio`'s conversion or the Burn dialog's phases.
- Versioning and releases: one SemVer version in the root `Cargo.toml`'s `[workspace.package]`, inherited by every crate, and a `vX.Y.Z` tag on `main` per release. Pushing the tag runs `.github/workflows/release.yml`, which checks the tag against the version, builds the Inno Setup installer from `installer/burnarr.iss` and attaches it to a draft GitHub Release. The installer reads and writes `settings.json` by running `burnarr.exe` with the flags in `crates/burnarr/src/installer_commands.rs`. See `docs/releasing.md`.

## Architecture

A Cargo workspace under `crates/`. The engine crates (`burnarr-project`, `burnarr-audio`, `burnarr-burn`, `burnarr-preview`, `burnarr-update`) never depend on GPUI or `burnarr-ui`, and `burnarr-ui` never depends on them; only the binary sees both sides.

- `burnarr`: the binary. It opens the main window (`main_window.rs`, with `project_file.rs`, `menus.rs`, `preview.rs`, `burn.rs`, `settings.rs`, `properties.rs` and `track_details.rs` beside it), the Burn dialog (`burn_dialog.rs`), the Settings dialog (`settings_dialog.rs`), the Project properties dialog (`properties_dialog.rs`) and the Track details dialog (`track_details_dialog.rs`), the last two on the text fields and Cancel/Apply footer in `edit_dialog.rs`, and owns app state, including the user's Settings (`settings.rs`, kept in `settings.json`). It reaches the file system only through `TrackIo`, `ProjectIo` and `SettingsIo` (file dialogs, track reads, `settings.json`), which tests replace with fakes. Its `build.rs` (logic in `build/notices.rs`) generates the About dialog's licence notices from `cargo metadata`, so a new dependency appears there with no extra step. On Windows it also draws the application icon (taskbar, Alt+Tab, the exe) from the `i-logo` symbol and colour tokens (logic in `build/app_icon.rs`) and links it in as icon resource 1, the one GPUI gives every window, beside a version resource built from the Cargo version and `LICENSE` (logic in `build/version_info.rs`).
- `burnarr-project`: the project model, pure: tracks and their read state, the Album title, Album artist and each track's typed title and artist (`AlbumTitle`, `Artist` and `TrackTitle`, which only hold what CD-Text can carry), adapting any other title or artist to what CD-Text can carry (`AdaptedText`), gap mode, selection and moves, disc layout and capacity in sectors, why Burn is off, and the `.burn` file format.
- `burnarr-audio`: reads audio files (Symphonia for exact frame counts, lofty for tag titles and artists) and converts them to CD audio. Its probe tests use committed fixtures made by `crates/burnarr-audio/tests/fixtures/make-fixtures.ps1` (needs ffmpeg).
- `burnarr-burn`: burning. The drive seam (`DriveList`, `Drive`); `FakeDrive`, always compiled, scriptable and recording what it was asked to write; `BurnJob::start(..) -> BurnHandle`, which converts every track into a per-burn cache under `%TEMP%\burnarr`, then writes, on its own thread, reporting `BurnEvent`s. The handle owns the cache: dropping it waits for the burn and deletes the cache. A `BurnSnapshot` makes the disc's CD-Text from the project's titles and artists (none when there are only file names), and `BurnOptions::cd_text`, the Write CD-Text checkbox, leaves it out. Setup and Failed copy are pure functions here (`setup.rs`, `failed.rs`), as is `cd_text`, which encodes a disc's titles and artists (`DiscText`) as CD-Text packs, shortening the longest when they don't fit, and the R-W subcode IMAPI2 writes them with. Windows-only code sits behind `cfg(windows)`: the `imapi` module (real drives; every COM call on a `ComThread`) and `desktop`'s Win32 side (holding off sleep and shutdown, the taskbar button), which is a no-op elsewhere.
- `burnarr-preview`: previewing a Track (ADR 0004). The `Previewer` seam starts a `Preview` that pauses, resumes, seeks and reports its position, length and state (playing, paused, ended, failed); dropping it stops it. `RodioPreviewer` plays through rodio with its decoders off, fed by `burnarr-audio`'s `FileAudio` (the file as it is, surround mixed down to stereo), on an output opened on its own thread at the first preview (`play` never waits for it; no output shows as the preview failing) and reopened after it goes away or wasn't found. `FakePreviewer`, always compiled, plays nothing and is driven by tests, so they never open an audio device; the binary's tests get it by default. The binary's `main_window/preview.rs` holds the one preview, checks it for its end or failure, and stops it on remove, New, Open, the Burn dialog and close.
- `burnarr-update`: whether an Update exists (ADR 0003). The pure decision (`is_update`, with `semver`, quiet about the Skipped version only at startup), `check`, and the `ReleaseSource` seam: `GitHubReleases` (`releases/latest` through `ureq` on the platform's own TLS; a 404 means no Release yet) and `FakeReleaseSource`, always compiled. Tests never touch the network. The binary's `main_window/update.rs` runs the checks and shows the Update prompt.
- `burnarr-ui`: the design system for GPUI: tokens, fonts, icons and components (`WindowFrame`, `TrackedText`, `Button`, `BurnButton`, `Dialog`, `ModalOverlay`, menus, `Choice`, `Check`, `Field`, `TextInput`, `ReadoutSelect`, `Meter`, `PreviewButton`, `PreviewDeck`, `Scrubber` and more). `burnarr_ui::init` also makes every `window.prompt(..)` draw as a Burnarr dialog, so use `window.prompt` for simple questions and confirms. Use `TrackedText` for any text whose CSS has `letter-spacing` or `text-shadow` (labels, the wordmark, display titles, readouts), because GPUI's own text supports neither. It knows nothing of tracks, discs or burning.
The design system lives in `docs/design/` and is the source of truth. `crates/burnarr-ui/build.rs` (logic in `build/codegen.rs`) generates `burnarr_ui::tokens` from `docs/design/tokens.json`, and `burnarr_ui::Icon` from the `<symbol>` sprite in `docs/design/reference.html`. Use tokens, never raw hex or font names; to change a value, edit `tokens.css` and `tokens.json` together, as `docs/design/README.md` says. A missing or malformed token fails the build. Fonts (Audiowide, Chakra Petch and VT323, all OFL) are bundled in `crates/burnarr-ui/assets/fonts/` and registered by `burnarr_ui::init`. Why it is built this way: `docs/adr/0001-gpui-without-component-library.md`.

`site/` is not a Cargo crate and the Rust gates don't cover it: it is the microsite at burnarr.tanbydynamics.co, one hand-written static page (no JavaScript) on the design system's tokens and components, served by an nginx image that `site/Dockerfile` builds from the repo root, copying the shared files (tokens, components, logo, `docs/screenshot.png`, the bundled fonts) from where they live. `.github/workflows/site.yml` builds it, runs `site/smoke.sh` against the container, and pushes it to GHCR from `main`. See `site/README.md`.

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
