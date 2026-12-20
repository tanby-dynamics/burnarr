# Burnarr design system

Burnarr is a desktop CD burner for Windows, macOS and Linux. It looks like an early-90s mixtape: worn indigo denim underneath, neon tube light on top. Use this folder to design or build any Burnarr UI, from a new dialog to a whole screen.

## Files

| File | What it holds | Read it when |
|---|---|---|
| [`tokens.css`](tokens.css) | Every colour, font, size, radius and glow as a CSS variable. **Single source of truth for values.** | Always, before writing any style. |
| [`tokens.json`](tokens.json) | The same values for non-CSS stacks. | Building with a toolkit that can't read CSS. |
| [`components.css`](components.css) | Ready-made classes for every component, built on the tokens. | Building UI in HTML/CSS, or porting a component to another toolkit. |
| [`reference.html`](reference.html) | Live catalogue of every component and state, plus the icon sprite (the single source of icon geometry). Open it in a browser. | Checking how something looks, or copying markup. |
| [`foundations.md`](foundations.md) | Colour roles, type, surfaces, glow, space, icons: what each token is *for*. | Choosing a colour, font or surface. |
| [`components.md`](components.md) | Each component: when to use it, anatomy, states, behaviour. | Placing or building any control. |
| [`patterns.md`](patterns.md) | Layout, dialogs, feedback, empty/error/progress states, keyboard, accessibility, copy. | Designing a screen or flow, or writing any UI text. |
| [`screens.md`](screens.md) | The existing screens: main window and Burn dialog, region by region. | Changing those screens, or matching a new one to them. |
| [`logo/`](logo/) | Exported logo for outside use: `burnarr-logo.svg` and a 1024px PNG (the `i-logo` symbol in `neon-cyan` on a rounded `denim-900` tile, as the app icon draws it), and `burnarr-social-preview.png` (1280×640, GitHub's social preview). Not generated: redraw them if `i-logo` or those colours change. | Using the logo in the README, on GitHub or elsewhere. |
| [`mockups/`](mockups/) | Design-canvas source for the boards: `Main.dc.html` is the Foundations board (not the main window, which is `TrackList.dc.html`), then `Components`, `TrackList` and `BurnDialog`. Runs only on the canvas (<https://claude.ai/artifact/2vy1ypMtnh2z5PUBaUhauw>). | Updating the canvas; otherwise prefer `reference.html`. |

## Vocabulary

These words have exact meanings everywhere in these docs.

- **Ground**: the textured denim window background (`.denim`). Never behind dense text.
- **Panel**: a solid indigo box that groups content (`.panel`).
- **Well**: a darker inset box for readouts, inputs and footer bars (`.well`).
- **Signal**: a neon colour. Each signal has exactly one meaning (see [Signals](foundations.md#signals)).
- **Glow**: light around a control, in its signal colour. **Soft** = resting and interactive. **Hot** = hover, pressed, selected-and-active, or playing.
- **Readout**: a value shown in the VT323 LCD font: totals, capacity, track numbers, write speed, drive letters, burn progress.
- **The Burn button**: the one orange control that starts writing a disc.

## The rules

Every Burnarr UI follows all of these. They are what makes something look like Burnarr.

1. **Values come from tokens.** Use `var(--token)` (or `tokens.json`). A raw hex or font name in a design is a bug, unless you are adding a new token.
2. **Each signal keeps its one meaning.** Cyan = act/select, orange = burn, magenta = play, lime = ready/OK and readouts, yellow = focus/warning, red = error/destructive. A new meaning needs a new signal, added to the tokens first.
3. **Orange is for burning only.** One Burn button per screen; nothing else is orange unless it reports a burn in progress.
4. **Glow is earned.** Only interactive or live things glow. At most one hot glow per region at a time, and the Burn button's glow is always on.
5. **Three fonts, three jobs.** Audiowide for the wordmark, dialog titles and Burn (18px and up, never sentences). VT323 for readouts. Chakra Petch for everything else, including values in tables.
6. **Text on panels, not on ground.** Dense content sits in a panel or well; the twill texture stays behind margins and headers.
7. **Every control is reachable and labelled.** Real buttons, inputs and links; 44×44px minimum targets; icon-only buttons have an accessible name; the yellow focus ring shows on keyboard focus.
8. **Disabled things say why.** The reason sits next to the control in plain text, never only in a tooltip. The one exception: Move up at the top of the list and Move down at the bottom are just disabled.
9. **Text meets 4.5:1.** Use only the text tokens on denim; `text-dim` only for hints and column headers.

## Designing a new UI

Follow these steps in order. Each ends on a check; finish it before moving on.

1. **Find the closest existing pattern.** Read [`patterns.md`](patterns.md) and [`screens.md`](screens.md) and name the pattern your UI is (a window region, a modal dialog, a confirm, a settings panel, a menu, a progress flow). *Done when* you can name it, or can say which part of the rules has no pattern yet.
2. **List the content and states.** Write down every piece of information and every action, then every state: empty, loading, normal, warning, error, disabled, in progress, done. *Done when* each action has its disabled reason and each state has its message.
3. **Assign roles.** For every element, pick its surface (ground, panel, well), its component from [`components.md`](components.md), its text role (display, title, body, label, small, readout) and, if it carries one, its signal. *Done when* no element is left without a component, and no signal is used for a second meaning.
4. **Lay it out.** Use the spacing scale and the layout rules in [`patterns.md`](patterns.md#layout). Place the primary action where the existing screens put it (bottom right of a dialog footer; right end of a window footer). *Done when* every gap and padding is a `space-*` token and the layout holds at the minimum window size.
5. **Write the copy.** Follow [Voice and copy](patterns.md#voice-and-copy). *Done when* every button is a verb, every error says what happened and what to do next, and there is no placeholder text.
6. **Build it from `components.css`** (or port those rules to your toolkit). Add a new component only when none fits, and add it to `components.css`, `reference.html` and `components.md` together.
7. **Check it against the rules.** Go through all nine rules above and the [accessibility checklist](patterns.md#accessibility) one by one. *Done when* every item passes, or you have listed the ones that fail and why.

## Changing the system

- Change values in `tokens.css` and mirror them in `tokens.json` in the same edit.
- Change a component in `components.css`, show it in `reference.html`, and describe it in `components.md`, together.
- Change the design canvas first if the change is visual and exploratory, then copy `mockups/` back from it.
