# Onboarding

Welcome to burnarr, a desktop CD burner written in Rust on [GPUI](https://gpui.rs), the UI framework behind the Zed editor. This guide gets you from a fresh machine to a running app, then shows you where things live and how we work.

**Where the project is:** the app opens its main window, styled by the Burnarr design system, but nothing behind it works yet. There's no track list and no burning. Windows is the only supported platform for now; macOS and Linux are the long-term plan.

## 1. Set up your machine

You need three things:

1. **Rust**, via rustup: `winget install Rustlang.Rustup`. You don't need to pick a version. `rust-toolchain.toml` pins one, and rustup installs it on your first build.
2. **The MSVC C++ build tools and a Windows SDK.** Rust can't link on Windows without them. In the Visual Studio Installer, modify your Visual Studio install (or install the free *Build Tools for Visual Studio*) and add these two components:
   - *MSVC x64/x86 build tools (latest)*
   - *Windows 11 SDK*

   If the build fails with `linking with link.exe failed`, these are missing. Rust then falls back to Git's unrelated `link.exe`.
3. **The GitHub CLI** (`gh`), for issues and pull requests.

## 2. Build and run

```powershell
git clone https://github.com/tanby-dynamics/burnarr.git
cd burnarr
cargo run
```

The first build takes a few minutes. You should see a dark denim window with a cyan glowing **BURNARR** wordmark in a custom title bar.

Before you push, make sure these pass. They're the bar for every change:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To run a single test, pass part of its name: `cargo test -p burnarr-ui stripes_are_one_line_width_thick`.

## 3. Find your way around

```
crates/
  burnarr/        the app: opens windows, will own app state
  burnarr-ui/     the design system in Rust: tokens, fonts, icons, components
    build.rs      generates tokens and icons from docs/design/ at build time
    examples/     specimen.rs, a visual check of text styles
docs/
  design/         the Burnarr design system (the source of truth for the UI)
  adr/            architecture decision records: why things are the way they are
CLAUDE.md         guidance for AI coding agents; also a good quick reference
```

Two boundaries matter:

- **`burnarr-ui` knows nothing about discs or burning.** It's only the look and feel.
- **Burning logic will live in its own crates, which must not depend on GPUI.** That keeps it testable without a window.

Read [docs/adr/](docs/adr/) before your first change. It's short, and it explains choices that otherwise look odd. For example, we use GPUI without a component library, and we draw text glow ourselves.

## 4. Work with the design system

Everything visual comes from [docs/design/](docs/design/). Start with its [README](docs/design/README.md), especially "The rules". Open [reference.html](docs/design/reference.html) in a browser to see every component.

How the design system reaches the code:

- **Tokens** (colours, fonts, type sizes, spacing) are generated from `docs/design/tokens.json` into `burnarr_ui::tokens`. Write `color::NEON_CYAN` and `space::S4`, never a raw hex value or pixel number. If a token is missing or malformed, the build fails.
- **Icons** are generated from the `<symbol>` sprite in `reference.html` into the `burnarr_ui::Icon` enum.
- **Fonts** (Audiowide, Chakra Petch and VT323) are bundled in `crates/burnarr-ui/assets/fonts/`, so the app never loads them from the web.

To change a value, edit `tokens.css` and `tokens.json` together in the same commit, then rebuild. To add a component, add it to `components.css`, `reference.html` and `components.md` together, as the design README requires, then build it in `burnarr-ui`.

### GPUI gaps we've filled

GPUI can't do everything CSS can. Where it falls short, we build the missing piece in `burnarr-ui` instead of dropping it from the design:

- **Letter spacing and text glow** (`letter-spacing` and `text-shadow`): use `TrackedText` for labels, the wordmark, display titles and readouts. For any other text, a GPUI `div` is fine.
- **The denim twill texture**: `Ground` paints it.
- **The title bar**: `TitleBar` draws it. The minimise, maximise and close buttons, dragging and snap layouts all go through GPUI's `WindowControlArea`, which hands them to Windows, so they need no click handlers.

To check that the text styles still match the design, run `cargo run -p burnarr-ui --example specimen` and compare the window with the same text in `reference.html`.

## 5. How we work

- **Issues** are in GitHub Issues on `tanby-dynamics/burnarr`. New issues get the `needs-triage` label. An issue is ready to pick up when it's labelled `ready-for-human` or `ready-for-agent`. [docs/agents/triage-labels.md](docs/agents/triage-labels.md) lists all five triage labels.
- **Branches and PRs:** never commit to `main` directly. Work on a branch and open a pull request.
- **Decisions:** when you make a choice that is hard to reverse, would surprise a newcomer, and came from a real trade-off, record it as a new ADR in `docs/adr/`. One paragraph is enough.
- **Vocabulary:** domain terms such as "project", "track" and "disc" will be defined in a `GLOSSARY.md` at the repo root as they're settled. Design terms (ground, panel, well, signal, glow, readout) are defined in the design system README.
- **AI agents:** `CLAUDE.md` and `.claude/skills/` set up AI coding agents. The skills are vendored from `mattpocock/skills` and pinned in `skills-lock.json`, so don't edit them in place; put project guidance in `CLAUDE.md` instead.

## Getting help

If something in this guide is wrong or out of date, fix it in your first PR. That's the most useful onboarding feedback there is.
