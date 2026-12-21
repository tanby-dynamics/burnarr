# Components

Each component's job, anatomy, states and behaviour. The CSS for every one is in [`components.css`](components.css) under the class named here; live examples and copyable markup are in [`reference.html`](reference.html).

When no component fits, design a new one from the [foundations](foundations.md) and add it to all three files together.

## Choosing an action control

| You need | Use |
|---|---|
| The main action of a screen or dialog (not burning) | Primary button |
| Other actions beside it, including Cancel | Secondary button |
| A low-emphasis action, link-like ("Show details") | Ghost button |
| An action that deletes or loses data | Destructive button, with a confirm if it can't be undone |
| A compact action on a list or selection | Icon button, usually in a toolbar group |
| Starting a burn | The Burn button, and nothing else |
| Choosing between 2–4 modes | Segmented control |
| Choosing one of a few rich options (drives, presets) | Choice cards |
| Choosing one of many plain options | Select |
| Several commands on one object | Menu (from a "more" icon button or right-click) |

## Buttons

**Class:** `.btn` plus one variant.

| Variant | Look | Use |
|---|---|---|
| `.btn--primary` | 2px cyan border on `denim-900`, cyan text, soft glow; hover fills with cyan tint and goes hot | One per region: the action the user most likely wants |
| `.btn--secondary` | 1px `denim-500` border on `denim-800`, primary text; hover `denim-600` | Cancel, Back, alternative actions |
| `.btn--ghost` | No border, muted underlined text | Tertiary actions, inline links in panels |
| `.btn--danger` | 2px red border, red text, soft red glow | Remove all, Erase, Discard |
| `:disabled` / `aria-disabled="true"` | 1px dashed `denim-500`, dim text, no glow | Any variant when unavailable |

- Label with a verb or verb phrase, sentence case ("Add tracks", "Erase disc"). Leading icon optional, 18px.
- Height 44px minimum, 22px side padding.
- With keyboard focus, the yellow focus ring sits 3px outside the button (when it shows: [Focus](foundations.md#focus)); Enter and Space press it.
- Prefer `aria-disabled="true"` over `disabled` when the button should stay focusable so its reason can be announced; pair it with `aria-describedby` pointing at the reason text.
- In GPUI: `Button::primary(id, label)` (or `secondary`, `danger`) `.focus(&handle).disabled(bool).on_click(..)`. A disabled button takes no focus and ignores clicks, so leave it out of a modal's focus order while it's off.

## Icon buttons and toolbar groups

**Classes:** `.icon-btn` (`--danger`, `--muted`), `.toolbar-group`.

- 44×44, 20px icon, cyan by default; `--danger` for remove, `--muted` for close.
- Always an `aria-label` naming the action and, where it helps, the object ("Move selected track up").
- Group related actions (reorder, remove) in a `.toolbar-group`; dividers between buttons come from the group.
- Disabled icon buttons go `text-dim`. If the reason isn't obvious from context (nothing selected), show it nearby.

## The Burn button

**Class:** `.burn-btn` (`--compact` in dialog footers).

- 68px tall (60px compact), 3px orange border, ember gradient, Audiowide caps "BURN" with the flame icon, permanent orange glow.
- Exactly one per screen. In the main window it opens the Burn dialog; in the Burn dialog it starts writing. Its label is always "BURN".
- Disabled (dashed brown border, no glow, brown flame and label) when the project can't be burned (empty, still reading, error rows, over 99 tracks, over capacity: [When Burn is off](patterns.md#when-burn-is-off)), or in the Burn dialog when no usable drive is chosen. The reason is always written beside it, in `neon-warn` small text, linked with `aria-describedby`. In GPUI: `BurnButton::new(id).disabled_because(reason)`.
- Placement: right end of the window footer bar; rightmost in a dialog footer.

## Form controls

**Classes:** `.field`, `.label`, `.input`, `.select` (`--readout`), `.field__hint`, `.field__error`, `.check` (`--warn`), `.segmented`.

- **Field:** a `.label` caption above the control, 6px gap, optional hint or error below. Wrap in `<label class="field">` or associate with `for`/`id`.
- **Input / select:** 44px tall, `denim-900` fill, `denim-500` border, cyan border on focus, red border plus `.field__error` and `aria-invalid="true"` when invalid.
- **Placeholder:** `text-dim` text in an empty input, only for what the field stands for when it's left empty (a track's title shows its file's name). It's never an example, an instruction or a stand-in for the label, and it goes as soon as there is text.
- **Hint** (`.field__hint`): muted `type-small` text under the control, for something true of the field's value that the value doesn't show ("CD-Text will read “03 denim heart”"). A field error takes its place.
- **Readout select** (`.select--readout`): for values that are readouts by nature (write speed), VT323 in lime.
- **Checkbox / radio:** native inputs in `.check`, 20px, cyan accent, the whole label is the hit target (44px tall). `.check--warn` (yellow) for an option with consequences, such as erasing a disc.
- **Segmented:** 2–4 mutually exclusive modes that change what's shown or how something is made, taking effect at once. In a dialog that applies only on Apply, use [choice cards](#choice-cards) instead. Buttons with `aria-pressed` in a labelled group; the pressed one is cyan with an inner ring, the others muted, brightening to `text-primary` on hover. Clicking a mode takes effect at once.
- Errors appear under the field after the user leaves it or submits, never while they're still typing the first time.
- In GPUI: `Field::new(label, control).error(..)` is `.field` with its label and error, and `.hint(..)` its hint; `TextInput` is an `.input` entity, `TextInput::new(text, cx)`, starting with its text all selected, with `set_invalid(bool)` for the red border, `set_placeholder(text)` for the placeholder and `TextInputEvent::Changed` on each edit. It edits with the usual keys (arrows, Home, End, Shift to select, Backspace (with or without Shift), Delete, Ctrl+A/C/X/V; a paste's line breaks and tabs become spaces) and leaves Enter to its dialog as the `Submit` action.
- In GPUI: `Check::new(id, label, checked).on_click(..)` and `ReadoutSelect::new(id, aria_label, options, selected).open(bool).on_open(..).on_select(..)`; the caller holds the state. The select's open list is drawn over everything below it (like a menu) and closes on a press outside it. Neither takes keyboard focus yet.

## Choice cards

**Classes:** `.choice-list`, `.choice`, `.choice__radio`, `.choice__key`, `.choice__name`, `.choice__detail`.

- For picking one of a few options that each need a status: drives, burn presets.
- Anatomy: radio circle · key (VT323, e.g. drive letter) · name and one-line detail · status badge. The key and badge are optional (the Gap mode cards in Project properties have neither).
- `role="radiogroup"` on the list, `role="radio"` and `aria-checked` on each card; arrow keys move the choice.
- Selected: cyan border, `denim-600` fill, soft cyan glow, filled radio dot, cyan key.
- An unusable option stays selectable so the user can see why it's unusable (its badge, plus the footer reason); the action that needs it is disabled instead.
- Extra options that apply only to the chosen card (Erase first) appear directly below the list.
- In GPUI: `Choice::new(id, key, name, checked).detail(..).badge(Badge).on_click(..)`, or `Choice::without_key(id, name, checked)`. Arrow keys don't move the choice by themselves: the radio group's owner handles them.

## Badges

**Class:** `.badge` plus `--ok`, `--warn`, `--muted`, `--error`, `--play`, `--burn`.

- A pill stating the status of one thing: a disc, a drive, a track. Uppercase label, 1–3 words, may include a readout value ("WRITING 42%").
- The variant is the signal for that status (see [Signals](foundations.md#signals)); `--muted` for neutral absence ("NO DISC").
- Badges report; they are never clickable.
- In GPUI: `Badge::new(label, BadgeTone::{Ok, Warn, Muted, Error, Play, Burn})`. In the Burn dialog: READY `Ok`, NO DISC `Muted`, NOT BLANK and BUSY `Warn`, NOT SUPPORTED `Error`.

## Alerts

**Class:** `.alert` plus `--info`, `--ok`, `--warn`, `--error`; `.alert__text`, `.alert__title`, `.alert__body`, `.alert__dismiss`.

- An inline message about the current screen or panel, with a leading icon (info, check-circle, warn, error).
- A dismissable alert ends with `.alert__dismiss`: an `i-close` icon (16px, `text-muted`, primary on hover) in a `target-min` square that reaches into the alert's padding, so the alert stays one line tall. Label it "Dismiss". Only alerts about something that already happened are dismissable (a skipped-files warning); alerts about a standing problem (error rows) stay until it's fixed.
- **Title and body:** an alert can put a semibold `.alert__title` over an `.alert__body` in `text-body` (4px apart, both inside `.alert__text`), as a failed burn does: the title names what happened ("Burn cancelled · this CD-R can't be used"), the body says what to do ("Insert a new blank CD-R to burn again."). In GPUI: `Alert::error(title).body(body)`.
- `role="status"` for info, ok and warn; `role="alert"` for errors.
- Text says what happened and what to do next in one or two sentences. Place it at the top of the region it's about, or directly above the action it blocks.

## Capacity meter

**Classes:** `.meter` with `data-state="ok|warn|error"` and `--fill`, `.meter__fill`, `.meter__tick`.

- A segmented LCD bar measuring the project against the disc: lime up to 74:00, yellow past 74:00 up to and including 80:00 (it won't fit a 74-minute disc), red over 80:00.
- A readout above it states "used / capacity" in the same colour, with a label ("8 TRACKS · 80 MIN CD-R").
- Ticks mark standard lengths (74:00 on an 80-minute disc). Over capacity, the bar is full and red, and the label shows how much is over ("8 TRACKS · OVER BY 04:02", the overage in red).
- The fill steps in whole 8px segments, rounding up, so any use at all lights one segment; the glow sits around the lit run, not in its gaps.

## Burn progress

**Classes:** `.progress`, `.progress__fill` with `--fill`, `.progress--convert`.

- The meter's orange sibling, 26px tall, used only while burning. Its fill steps in whole 10px segments, 3px apart.
- `.progress--convert` is cyan, for Converting: the disc isn't touched yet, so it doesn't take the burn's orange. The percentage readout is cyan with it.
- Above it: a `.label` phase ("CONVERTING TRACK 3 OF 8", "PREPARING", "WRITING TRACK 4 OF 8", "FINISHING") and the percentage as a large orange readout. Below: the current track as a readout ("04 · DENIM HEART") while a track is being written.
- `role="progressbar"` with `aria-valuenow`.
- GPUI: `Progress::new(fill, ProgressTone::{Burn, Convert})`.

## Track list and rows

**Classes:** `.track-list`, `.track-list__head`, `.track-row` (+ `__num`, `__grip`, `__title`, `__artist`, `__file`, `__reason`, `__len`, `--error`), `.track-list__drop-line`, `.preview-btn`, `.dropzone`.

- Columns: preview button · number (VT323 24px) · grip · title over artist · file name · length (Chakra 500 15px, `tabular-nums`). The preview and grip columns have blank headers. Narrow windows scroll the list horizontally inside its panel (min width 640px).
- The artist (`.track-row__artist`, muted) is the Track artist, styled the same when it comes from the Album artist. A track with none leaves it out and centres its title. Every row has the same height (`--row-height`), with or without one.
- Rows that don't fit scroll under the column header, with the [scrolling well's](#scrolling-well) scrollbar beside them. The header keeps the scrollbar's 12px clear on its right so its labels stay over their columns.
- `role="listbox"` with rows as `role="option"`; multi-select allowed.

| State | How to show it |
|---|---|
| Default | No fill; dim number; preview ring `denim-300` |
| Hover | `denim-600` fill; preview button turns cyan (also while selected) |
| Selected (`aria-selected="true"`) | `denim-600` fill, 3px cyan inner left edge, cyan number and title |
| Playing (`.is-playing`) | Sound is coming out: magenta 8% fill, 1px magenta inner ring, soft magenta glow (`glow-soft` in `glow-play`), magenta number and title; the preview button magenta with its hot glow and the pause icon |
| Paused | The preview button keeps a magenta ring with the play icon and no glow (`.preview-btn.is-paused`); the row has its normal or selected look |
| Dragging (`.is-dragging`) | The lifted copy under the cursor: `denim-500` fill, the whole row at `opacity-lift` (60%) so the drop line and rows beneath show through, no shadow, 12px nudge, cyan number and title; carrying several tracks, a cyan "N TRACKS" label in the file column. A dashed cyan `.track-list__drop-line` (inset 12px) marks the drop point on the edge of the row it goes before, or under the last row |
| Error (`.track-row--error`) | No fill; red number; 18px red error icon before the title; the red reason (`.track-row__reason`, `type-small`) in place of the file name, linked by `aria-describedby` |

- Selected and playing can both apply; playing wins visually. The full magenta row and glow mean only that sound is coming out.
- The preview button (`.preview-btn`, a 40px ring with a 16px icon, centred in a 44×44px target that all takes the press) is named "Preview <Track title>" at rest or paused and "Pause preview" while playing. ▶ starts the Track from the beginning, stopping any other preview; ❚❚ pauses; ▶ on a paused Track resumes it. Rows still being read, "File not found" and "Can't read this file" rows leave the cell empty, with no disabled button; too-short and 5.1 rows keep it (5.1 is mixed down to stereo). Pressing it never selects the row, starts a drag or, double-clicked, opens Track details. It isn't in the Tab order: Space previews the focused row.
- GPUI: `PreviewButton::new(id, label).look(PreviewLook::{Rest, Playing, Paused}).lit(selected).lit_with(row_group)`.
- An error row can also be selected: it gets the selected fill, edge and title, and keeps its red number, icon and reason.
- The dropzone sits after the last row, dashed, outside the scrolling rows so it stays in view. While files are dragged anywhere over the window, `.is-over` turns it cyan (border, text and a 6% cyan fill). When the list is empty, use the [empty state](#empty-state) instead: its panel is the dropzone and lights the same way (dashed cyan border, 6% cyan fill).
## Preview deck

**Classes:** `.deck`, `.deck__play` (`.is-playing`), `.scrubber`, `.scrubber__fill`.

- Play/pause, what's previewing ("Previewing · Title — Artist"), elapsed and total readouts, scrubber. The deck and each row's [preview button](#track-list-and-rows) control the same preview, so they always agree. There's no Stop.
- Lives in the window footer bar, first, growing to fill the space left of the capacity meter. A 48px `.deck__play` button, then a column: the line of text (`type-row-title`, one line, cut off with "…") over `[elapsed] [scrubber] [total]`.
- Only one track previews at a time; starting another stops the first.

| State | Button | Text | Readouts and scrubber |
|---|---|---|---|
| Stopped | ▶, no glow | "Preview stopped · click ▶ on any track" | 00:00 and "--:--" muted, empty |
| Nothing to preview | ▶, disabled (dashed `denim-500` ring, dim icon) | "Add tracks to preview" (empty list) or "No tracks to preview yet" (only reading, missing or unreadable rows): the written reason, which also describes the button. A failure shows instead while it lasts (see Failed), in `neon-error`, beside the same disabled button | as Stopped |
| Previewing (`.is-playing`) | ❚❚, magenta glow, "Pause preview" | "Previewing · Neon Highway — The Late Shift" (just the title with no artist) | elapsed as a magenta readout, total muted, the scrubber filling |
| Paused | ▶, no glow | "Paused · Neon Highway — The Late Shift" | held where they stopped |
| Failed | ▶, no glow | the failure in `neon-error`: what happened, then what to do: "Can't preview · no audio output found. Connect speakers or headphones.", "Can't preview · Neon Highway stopped partway through. Replace its file if it's damaged.", until the next preview starts, even once nothing is left to preview | as Stopped |

- Readouts are `mm:ss`, rounded down. The button is named "Pause preview" while previewing, "Resume preview" while paused and "Start preview" while stopped.
- ▶ while stopped previews the first selected Track that can be previewed, or else the first in the list. After a Track ends the deck forgets it.
- **Seeking:** the scrubber (`.scrubber`, a 6px bar in a 44px hit target, never narrower than 120px) jumps where it's clicked and follows a drag live. While it has focus, ←/→ move 5 seconds and Home/End go to the start or 5 seconds from the end; the yellow focus ring shows round it. It's in the Tab order after the deck's button, and before Burn. Seeking keeps a paused preview paused and a playing one playing; while stopped it does nothing. It's a slider named "Preview position", whose value is the elapsed time.
- GPUI: `PreviewDeck::new(id, label, text, Scrubber::new(id, "Preview position").fill(f).value(elapsed).focus(&h).on_seek(..)).look(PreviewLook::..).disabled(..).failed(..).readouts(elapsed, total).focus(&h).on_toggle(..)`. `Scrubber` knows nothing of time: it reports `Seek::{To(fraction), Back, Forward, Start, End}`.

## Menus

**Classes:** `.menubar`, `.menu`, `.menu__item` (`--danger`, `[aria-disabled="true"]`), `.menu__shortcut`, `.menu__reason`, `.menu__sep`.

- Context menus (right-click a track), the title-bar menus (File, Edit, Disc, Help) and "more" (`i-more`) menus.
- Items are verbs; "…" when the item opens a dialog. Shortcuts right-aligned as readouts. Destructive items last, after a separator, in red.
- **Disabled items** are dimmed to `text-dim` (a red item too) and keep their place; their reason is a second line under the label in `type-small` `neon-warn` text (`.menu__reason`, rule 8: never only a tooltip). Move up and Move down at the ends of the list have none. Clicking one, Enter on it, or its shortcut does nothing, and the menu stays open.
- **Menu bar** (`.menubar`): the menu headers sit at the right of the title bar, before the window controls, outside its drag area. Clicking a header opens its menu under it and clicking it again closes it; while one is open, pointing at another header opens that one. Pressing a header, dragging to an item and releasing runs the item, as in other Windows apps; releasing outside the menu and the bar closes it. The open menu's header, and the highlighted header while the bar has focus, fill `denim-600`.
- **Context menu:** opens with its top-left corner at the pointer, moved in to stay 8px inside the window.
- Clicking outside a menu closes it. Menus draw above everything but modals, and while a modal is open the menu bar does nothing.
- `role="menubar"` / `menu` / `menuitem`; ↑/↓ move between items (wrapping round, skipping separators), ←/→ between the menu bar's menus, Enter activates, Escape closes and returns focus. Opened from the keyboard, a menu highlights its first item; the highlight follows the pointer too.
- In GPUI: `MenuBar` (in `WindowFrame::menu_bar`) and `ContextMenu`, each with a `MenuState` entity; items are `MenuItem::new(label, action).shortcut(..).disabled_because(..).danger()` (`.disabled(..)` for an item that's off with no reason written), and running one dispatches its action from where focus was, so an item and its shortcut always do the same thing. Shortcut readouts are plain GPUI text, not `TrackedText`: VT323 has no arrows, and only GPUI's text falls back to another face for "↑" and "↓".

## Tabs

**Classes:** `.tabs`, `.tab`.

- For switching between sibling views of one thing, such as sections of Settings. Not for steps in a flow.
- Selected tab: cyan text and 2px underline with soft text glow. `role="tablist"`/`tab`, arrow keys move.

## Panels, wells and window bars

**Classes:** `.panel`, `.well`, `.window`, `.titlebar`, `.wordmark`, `.menubar`, `.window__header`, `.window__body`, `.footerbar`.

See [Surfaces](foundations.md#surfaces) for which to use, and [Layout](patterns.md#layout) for how they combine into a window.

### Scrolling well

`.well--scroll` is a well whose content scrolls, for long reference text inside a dialog (the About dialog's licence notices). Give it a fixed height.

- **Scrollbar:** a 12px track at the well's right edge, inside its border, with no fill. The thumb is a pill 6px wide (3px clear of each side) in `denim-400`, at least 24px long, and as long as the share of the content in view. It shows only when the content overflows.
- **States:** hovering the scrollbar or dragging the thumb turns the thumb `text-dim`. No glow: it is chrome, like the window controls.
- **Behaviour:** the wheel scrolls; dragging the thumb scrolls in proportion; pressing the track brings the thumb's middle to the pointer and keeps dragging from there.
- In GPUI: a `list` with `ListState::measure_all()`, then `Scrollbar::new(id, &list_state)` after it in a row.

### Window controls

Burnarr draws its own title bar, so it draws the minimise, maximise/restore and close buttons too. They sit at the far end of the title bar (right on Windows and Linux, left on macOS), after the menu bar.

- **Anatomy:** three borderless buttons, `target-min` wide and the full title-bar height, each holding a 16px icon (`i-minimize`, `i-maximize` or `i-restore` while maximised, `i-close`) in `text-muted`. The title bar's right padding is dropped so the close button meets the window edge.
- **States:** hover fills `denim-600` and turns the icon `text-primary`. No glow: they are window chrome, not app actions. Close does not use `neon-error`, because closing the window is not destructive (a burn in progress asks for confirmation; see [patterns](patterns.md#burning)).
- **Behaviour:** the platform owns them: snap layouts on hover of maximise (Windows), double-click on the rest of the title bar maximises, and dragging the title bar moves the window.
- **Disabled close:** while a cancelled burn waits for the drive (the Burn dialog's Stopping state), close is off: its icon turns `denim-300`, it has no hover, and clicking it, Alt+F4 or the taskbar's Close do nothing. In GPUI: `WindowFrame::close_disabled(true)`, and the window's should-close hook refuses.

**Classes:** `.window-controls`, `.window-controls__btn`.

### Title-bar version

The app's version straight after the wordmark, then what's known about it: "1.0.1", "1.0.1 latest" or "1.0.1 update available". [Main window](screens.md#title-bar-version) says when each shows.

- **Anatomy:** `type-small`, `text-muted`, no "v". "latest" is muted too. "update available" is a `neon-cyan` link, the full title-bar height and outside the drag area, underlined on hover. No glow.
- **Narrow windows:** it never shortens; the document's name does.
- **While a dialog or prompt is open** the link looks the same but does nothing and has no hover, like the title-bar button.
- In GPUI: `WindowFrame::version(TitleBarVersion::new(..))`, with `.note(..)` or `.link(.., handler)`.

**Classes:** `.titlebar__version`.

### Title-bar button

A button that acts on the open document, straight after its name in the title bar: Save (`i-save`, "Save project") in the main window.

- **Anatomy and states:** as the window controls: borderless, `target-min` wide, the full title-bar height, a 16px `text-muted` icon, and a `denim-600` hover with a `text-primary` icon. No glow.
- **Long names:** the document's name shortens with an ellipsis; the " •" marker and the button always stay in view.
- **While a dialog or prompt is open** it looks the same but does nothing and has no hover, like the menu bar.
- In GPUI: `WindowFrame::document_button(TitleBarButton::new(..))`, with `WindowFrame::unsaved(true)` for the marker.

**Classes:** `.titlebar__document`, `.titlebar__name`, `.titlebar__unsaved`, `.titlebar__btn`.

## Dialog

**Classes:** `.scrim`, `.dialog` (`--sm`, `--md`), `.dialog__header`, `.dialog__title` (`--burn`, `--danger`), `.dialog__body`, `.dialog__footer`, `.dialog__actions`.

- Header: icon + title in Audiowide (cyan by default, orange for the Burn dialog, red for destructive confirms) and a close icon button.
- Body: 22px gaps between groups.
- Footer: a status or reason line on the left, actions on the right (secondary, then primary or Burn, rightmost).
- 720px max width; `--sm` (480px) for confirms, `--md` (560px) for prompts with three answers. Footer buttons sit in one row; ones that can't fit wrap, never overflow. See [Dialogs](patterns.md#dialogs) for behaviour.
- The `.scrim` covers the window below the title bar only, so the window can still be dragged, minimised, maximised and closed while a dialog is open.
- A title that may not fit on one line (a prompt's question carries the project's name) wraps and goes without its glow: the app can't draw glowing text across lines.

### Prompts

A prompt is a `.dialog--sm` (`.dialog--md` with three answers) for one short question with two or three answers: "Save changes to Summer mix?" with **Don't save**, **Cancel** and **Save**. In the app, every `window.prompt(..)` draws as one (`burnarr_ui::install_prompts`).

- Header: the level's icon (info, warning, or error in red for a critical prompt) and the question as the title. No close button; Escape and Cancel close it.
- Body: the detail, if any, in `type-body` `text-body`. With no detail there is no body, and the footer has no top border.
- Footer: the answers, right-aligned in the order given, with the main answer (the prompt's OK) last as a primary button. In a critical prompt that can be cancelled (a destructive confirm) that answer is a danger button and Cancel takes the first focus; otherwise the main answer does.
- Keys: Tab and Shift+Tab go round the answers and never leave the prompt; Enter or Space presses the focused one; Escape is Cancel. A prompt with a single answer ("Close") takes Escape as that answer.

## Empty state

**Classes:** `.empty`, `.empty__title`, `.empty__text`.

- A 56px icon in its signal colour, an Audiowide title stating the situation ("No tracks yet"), one sentence on what to do, and the primary action.
- Sits inside the panel it replaces, centred.
