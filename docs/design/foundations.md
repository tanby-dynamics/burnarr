# Foundations

What each token is for. Values live in [`tokens.css`](tokens.css); hex values here are a convenience copy, and `tokens.css` wins if they differ.

## Denim

The denim scale is the whole non-signal palette. Darker means further "in"; lighter means raised or active.

| Token | Hex | Role |
|---|---|---|
| `denim-900` | `#081226` | **Well**: readouts, inputs, footer bars, title bar, burn progress track. |
| `denim-800` | `#0C1A36` | **Panel** and dialog body; secondary button fill. |
| `denim-700` | `#0E1E3E` | **Ground** colour under the twill texture. |
| `denim-600` | `#122650` | Hover and selected fill: rows, menu items, selected choice card. |
| `denim-500` | `#1B3468` | Resting borders, dividers, scrubber track, dragging row. |
| `denim-400` | `#2A4A88` | Dialog and menu border (one step stronger than a panel). |
| `denim-300` | `#3A5590` | Inactive rings: preview buttons, radio circles, drive letters. Borders only, never text. |

## Signals

Each neon signal has exactly one meaning. Pick the signal by meaning, never by looks.

| Token | Hex | Meaning | Used for | Never for |
|---|---|---|---|---|
| `neon-cyan` | `#2EF2FF` | Act / selected | Primary buttons, links, selection, active tab, checkbox accent, the wordmark | Status that isn't selection |
| `neon-burn` | `#FF7A1A` | Burning | The Burn button, burn progress, "writing" badge, Burn dialog title | Anything else, including warnings |
| `neon-play` | `#FF4FD8` | Audio playing | Preview buttons while playing, now-playing row, preview deck | Selection, branding |
| `neon-ok` | `#C6FF4A` | Ready / fits / success | Capacity up to 74:00, blank disc badge, verified, success state, readout accents | Actions |
| `neon-warn` | `#FFE14D` | Attention | Focus ring, capacity past 74:00, erase warnings, disabled-reason text | Errors that block |
| `neon-error` | `#FF4A5C` | Error / destructive | Over capacity, failed burn, invalid input, remove/delete actions | Plain emphasis |

Every signal has a matching `--glow-*` token: the same colour at reduced alpha for shadows.

When you need a meaning not in this table, add a new signal token instead of reusing one.

## Text

| Token | Hex | Contrast on `denim-800` | Use |
|---|---|---|---|
| `text-primary` | `#E6EEFF` | 14.8:1 | Titles, values, button labels |
| `text-body` | `#C9D6F2` | 11.8:1 | Paragraphs and longer explanations |
| `text-muted` | `#9DB0D8` | 7.9:1 | Labels, secondary lines (artist, file name), hints |
| `text-dim` | `#7A8FBF` | 5.3:1 | Column headers, drop-zone text, placeholders only |

Signal colours may also be text, for the signal's own meaning (an error message in `neon-error`, a readout in `neon-ok`). All signals pass 4.5:1 on `denim-800`, `denim-900` and `denim-600` (red is the lowest, 4.5:1 on `denim-600`). Disabled Burn text (`burn-disabled-text`, 4.4:1) is exempt as a disabled control.

## Type

| Family | Token | Job |
|---|---|---|
| Audiowide | `--font-display` | Wordmark, dialog and empty-state titles, the Burn button. 18px minimum. One line, never sentences. |
| Chakra Petch | `--font-ui` | All interface text: labels, rows, body, buttons, values in tables (with `tabular-nums`). |
| VT323 | `--font-readout` | Readouts: totals, capacity, track numbers, write speed, drive letters, burn percentage, menu shortcuts. |

All three are on Google Fonts under the SIL Open Font License; bundle them with the app rather than loading from the web.

| Token | Spec | Typical use |
|---|---|---|
| `type-display-xl` | Audiowide 48 / 1.0 | Wordmark on splash or about |
| `type-display-md` | Audiowide 30 / 1.1 | Dialog title |
| `type-title` | Chakra 600 · 24 / 1.2 | Project name, page title |
| `type-row-title` | Chakra 600 · 16 / 1.3 | Track title, choice card name |
| `type-body` | Chakra 400 · 15 / 1.5 | Body text, controls |
| `type-small` | Chakra 400 · 13 / 1.4 | Secondary lines, hints, errors under fields |
| `type-label` | Chakra 600 · 12 / 1.3, uppercase, +0.14em | Field labels, column headers, section labels |
| `type-readout-lg` | VT323 40 / 1.0 | Burn percentage, hero readouts |
| `type-readout` | VT323 22 / 1.0 | Totals, write speed |

Track numbers in rows use VT323 at 24px; drive letters on choice cards use VT323 at 34px.

## Surfaces

| Surface | Recipe | Holds |
|---|---|---|
| **Ground** | `.denim`: `denim-700` + two 1px twill lines at ±45° | The window. Margins, headers, space around panels. |
| **Panel** | `denim-800`, 1px `denim-500` border, `radius-md`, 14px padding | Lists, grouped content, cards. |
| **Well** | `denim-900`, 1px `denim-500` border, `radius-md` | Readout boxes, inputs, summary strips, footer and title bars (as full-bleed bars without radius). |
| **Dialog** | `denim-800`, 1px `denim-400` border, `radius-lg`, `shadow-dialog` + faint cyan outer ring | Modal content, over `--scrim`. |
| **Menu** | `denim-800`, 1px `denim-400` border, `radius-md`, drop shadow | Context and dropdown menus. |

Stacking: ground → panel or dialog → well. Never put a panel inside a panel; use a well or a divider (`1px denim-500`) instead.

## Glow

Glow is light, not decoration: only interactive or live things get it.

| Level | Recipe | When |
|---|---|---|
| None | — | Static content, disabled controls, secondary/ghost buttons. |
| Soft | `box-shadow: var(--glow-soft) var(--glow-<signal>)` (8px) | Resting primary and destructive buttons, readouts, the selected choice card. |
| Hot | `var(--glow-hot)` (18px) + an inset glow | Hover/press on a primary control, the playing row and preview button. |
| Burn | 22px orange + inset, always on | The Burn button only. |

Text glow (`text-shadow`) is for display type and readouts only. At most one hot element per region (a panel, a dialog, a footer bar).

## Focus

`:focus-visible` gets `outline: 2px solid var(--neon-warn); outline-offset: 3px` (in `tokens.css`). It is separate from glow and is never removed. Inside menus the offset is -2px so it stays within the menu.

When it shows follows the browser's `:focus-visible`: a focused text input always shows it, however it got focus; any other focused control shows it from a key press until the next mouse press. Moving the mouse never hides it. In GPUI, `burnarr_ui` decides this for every component, and the mouse presses are watched by `WindowFrame`.

## Space and shape

- **Space scale:** `space-1` 4 · `space-2` 8 · `space-3` 12 · `space-4` 16 · `space-6` 24 · `space-8` 32 · `space-12` 48. Window side padding is 28px; dialog padding is 28px horizontal.
- **Radius:** `radius-sm` 2px (meters, menu items) · `radius-md` 4px (buttons, inputs, panels, wells) · `radius-lg` 6px (Burn button, dialogs) · `radius-pill` (badges, round buttons, scrubber).
- **Sizes:** `target-min` 44px (every hit target), `row-height` 54px (track rows), `burn-height` 68px (60px compact in dialogs).

## Icons

The icon sprite in [`reference.html`](reference.html) is the single source of icon geometry: copy `<symbol>`s from there.

- 24×24 grid, 1.75px stroke, `fill: none`, square caps. Transport icons (play, pause, stop) are solid fills.
- Icons take `currentColor` from their control and glow only when the control glows.
- Sizes: 16px in round preview buttons and the title bar, 18px in text buttons, 20px in icon buttons and alerts, 28–30px in the Burn button and dialog titles, 56px in empty states.
- Decorative icons get `aria-hidden="true"`. An icon that is the only content of a button relies on the button's `aria-label`.
- Available: play, pause, stop, add, folder, grip, remove, up, down, track, disc, drive, eject, burn, check, check-circle, close, warn, error, info, settings, more, volume, edit, save, logo, minimize, maximize, restore (the last three are window controls in the title bar). Draw a new icon in the same grid and stroke, and add it to the sprite.

## Motion

Keep motion small and fast, like a hardware display.

- Hover and state changes: 120ms ease on colour, background and shadow (`.btn` has it).
- Meters and progress bars move in steps of whole segments rather than gliding.
- No bounce, slide-in panels or animated backgrounds. Respect `prefers-reduced-motion` by dropping transitions.
