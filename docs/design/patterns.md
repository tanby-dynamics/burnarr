# Patterns

How components combine into screens and flows, and how Burnarr behaves and speaks. Component details are in [`components.md`](components.md).

## Layout

### The window

Every Burnarr window stacks the same regions, top to bottom, on the **ground**:

1. **Title bar** (`.titlebar`, well colour, full width): logo + wordmark + version + document name (and a button that acts on the document, such as Save) on the left, menu bar on the right. Burnarr draws its own title bar on every OS. Window controls follow the OS: left on macOS, right on Windows and Linux.
2. **Header** (`.window__header`, 20px × 28px padding): a `.label` kind ("AUDIO CD PROJECT") over a `type-title` name on the left; the region's actions on the right (primary button, then toolbar groups).
3. **Body** (`.window__body`, 28px side padding): one panel that grows to fill the height and scrolls internally.
4. **Footer bar** (`.footerbar`, well colour, full width): live status on the left (preview deck, meters), the window's main action on the right.

Minimum window size is 960×640. Content regions wrap (`flex-wrap`) rather than overflow; wide tables scroll inside their panel.

### Spacing

- Between regions of a window: 20px. Inside a panel: 14px padding. Between groups in a dialog body: 22px. Between a label and its control: 6px. Between related buttons: 12px.
- Anything not covered here uses the nearest `space-*` token.

### Alignment

- Primary action: right end of the footer bar or dialog footer. Destructive actions sit away from it (left of Cancel, or in a menu).
- Readouts align right when paired with a label on the left ("8 TRACKS · 80 MIN CD-R" ··· "33:32 / 80:00").
- Numbers in columns use `tabular-nums` (Chakra) or VT323 so digits line up.

## Dialogs

- **Use a dialog** for a task that needs a decision before continuing (Burn, confirm erase, project settings). Use an inline alert or the footer for information that doesn't block.
- Modal: `aria-modal="true"`, labelled by its title, focus moves to the first useful control on open, focus is trapped inside (Tab and Shift+Tab go round the dialog's controls), Escape and the close button cancel, focus returns to the control that opened it.
- While a dialog is open the menu bar and the app's shortcuts do nothing; only the dialog's keys work (Escape, Tab, Enter). The scrim stops below the title bar, so dragging the window and its minimise, maximise and close buttons still work. Closing the window while a question is open does nothing more: the open question has to be answered first.
- Simple questions (save changes, confirms) are [prompts](components.md#prompts).
- One primary action per dialog, rightmost in the footer. In the Burn dialog that action is the Burn button; everywhere else it is a primary or destructive button.
- A dialog that only tells (About) has one action, **Close**, as its primary button, and Escape does the same. Long reference text, such as licence notices, scrolls inside a `.well` so the dialog keeps its header and footer on screen.
- A dialog of options (Settings) changes nothing until **Save** (primary); **Cancel** and Escape drop the changes. If Save fails, a prompt says why and the dialog stays open, so Save can be tried again.
- A dialog that edits the project (Project properties, Track details) changes nothing until **Apply** (primary, and Enter in a field), which marks the project changed only if a value changed; **Cancel** and Escape drop the edits. Apply is off while a field error shows.
- A prompt that only tells (a result, an error with nothing to retry) closes with **Close**, as About does.
- The footer's left side states the current situation or why the primary action is disabled. When one field is the cause, its field error in the body is that reason, and the footer needn't repeat it.
- A dialog may change body content through phases (setup → in progress → done) instead of opening another dialog; keep the header and footer in place and change their text.

### Confirming destructive actions

Use a `.dialog--sm` with a red `.dialog__title--danger` when an action loses data that can't be recovered (erasing a CD-RW, cancelling a burn in progress).

- Title states the action as a question: "Erase this CD-RW?"
- Body says exactly what will be lost: "Everything on the disc in drive F: will be deleted."
- Buttons: "Cancel" (secondary, gets initial focus) and the action as a verb in a `.btn--danger` ("Erase disc"). Never "OK" or "Yes".
- Removing tracks never confirms, whatever the count: it only takes them out of the project and never touches their files. (Undo is out of scope for now.)

## Feedback and states

Design every one of these for any new screen. Each has a home:

| State | Show it with | Where |
|---|---|---|
| Empty | Empty state with the primary action | Inside the panel it replaces |
| Loading (under 1s) | Nothing; keep the previous content | — |
| Loading (longer) | `.label` "LOADING…" with a stepping meter, or row placeholders in `denim-600` | In place of the content |
| Normal | — | — |
| Warning | `.alert--warn`, or yellow meter/badge | Top of the affected region |
| Error | `.alert--error` with what to do next; red badge or field error on the thing at fault | Top of the region, and on the thing |
| Disabled | Dashed control plus written reason | Reason beside the control |
| In progress | Orange progress (burning) or cyan meter (other work), phase label, percentage readout | In the dialog or region doing the work |
| Done | Lime check-circle, short result, next action | Replaces the progress |

### Burning

Burning is the one operation that can ruin a disc, so it is the loudest state in the app.

- Before Burn, setup shows every drive with a badge and keeps it current by asking the drives about every 2 seconds, so inserting or swapping a disc updates the dialog without a refresh button. The footer says, in yellow, the one thing stopping the burn for the chosen drive, phrased as what to do ("Insert a blank CD-R in drive G:"); Burn stays off while it shows. When nothing stops it, the footer instead says how the project fits the real disc ("33:32 fits on this disc · 46:28 spare"). The exact table is in [Burn dialog](screens.md#burn-dialog).
- Setup choices (write speed, Eject when done, Write CD-Text) are per burn: they start at MAX and ticked every time and are never saved with the project.
- Every track is converted before the disc is touched. That phase is cyan, like any other work in the app; orange starts only once the drive has the disc (Preparing, Writing, Finishing).
- While writing: orange progress bar, phase label, large percentage readout, current track readout, and a line saying not to interrupt. The phase label and percentage come from what the drive has written so far, so they are honest about the lead-in and lead-out, which take real time.
- The project is frozen from pressing Burn until the dialog closes; the burn works from a snapshot of it.
- **Closing the window during a burn** (the close button, Alt+F4, the taskbar): in setup, Done or Failed nothing about the burn is asked. While converting, closing cancels as Cancel does, without asking, then the usual close follows (the save prompt if there are unsaved changes). From Preparing on, a [danger confirm](#confirming-destructive-actions) asks "Stop burning and close?" · "This CD-R will be unusable." with **Keep burning** (focused) and **Stop and close** (danger). Keep burning carries on. Stop and close cancels and shows Stopping, where further closes do nothing; burnarr closes only once the drive has let go, never mid-write. With unsaved changes the save prompt comes after the drive stops; Cancel there leaves burnarr open on Failed.
- **Windows around a burn** (Windows only): from pressing Burn until Done or Failed shows, the computer doesn't go to sleep (the display still may). From Preparing until the drive lets go (Writing, Finishing, Stopping), shutdown, restart and log-off are held off: Windows lists burnarr with the reason "Burning a CD · shutting down now leaves the disc unusable". Converting doesn't hold them off. If the user forces the session to end anyway, the burn is cancelled and burnarr doesn't wait for the drive; the next launch shows the interrupted-burn alert. The taskbar button spins while Converting and Preparing, fills with the write's progress while Writing (full while Finishing, frozen while Stopping), turns red on Failed and clears on Done; on Done or Failed it flashes once if burnarr isn't in front.
- **After a cut-off burn:** each burn's cached audio sits in its own folder, locked while the burn runs, and the burn marks the folder with the drive's letter while the drive has the disc. At startup burnarr deletes every cache folder it can lock (never another running burnarr's), and if one was still marked shows a one-time yellow warning in the main window: "The last burn was interrupted · that CD-R can't be used" over "If drive E: stays busy, eject the disc.".
- **Cancelling:** while converting, Cancel asks nothing: the burn stops, its cache is deleted and the dialog goes back to setup; the disc was never touched. From Preparing on, Cancel asks with a [danger confirm](#confirming-destructive-actions), "Cancel this burn?" · "Cancelling leaves this CD-R unusable." with **Keep burning** (focused) and **Cancel burn** (danger). Cancel burn asks the drive to stop at its next progress, and the dialog shows **Stopping**: the bar holds where it was, the label reads "STOPPING", the line under it reads "Stopping… the drive may take a few minutes", there is nothing to click, Escape does nothing and the window's close button is off, until the drive lets go. Then Failed: "Burn cancelled · this CD-R can't be used" over "Insert a new blank CD-R to burn again." If the burn ends while the confirm is open, the answer changes nothing.
- When done: lime "Disc ready" with what was written and where, then "Back to project". On failure: one red alert whose title says whether the disc survived ("Burn stopped · the disc wasn't touched", or "Burn failed at 61% · this CD-R can't be used") and whose body says what happened, then what to do ("The drive ran out of audio to write (buffer underrun). Try a slower write speed or another disc."). **Try again** (primary) goes back to setup and reuses the converted audio; a track that couldn't be read offers only **Back to project**, where it is now an error row. The full copy is in [Burn dialog](screens.md#burn-dialog).

### Capacity

Capacity is always visible in the main window footer. The meter's label names the gap mode ("8 TRACKS · GAPLESS · 80 MIN CD-R", or "· 2-SECOND GAPS"), which is set in [Project properties](screens.md#project-properties-dialog); clicking the label opens it. Adding tracks past 74:00 turns the meter yellow (the project no longer fits a 74-minute disc); past 80:00 turns it red, disables Burn with "Over by 04:02, remove tracks to fit", and the meter's label states the overage ("8 TRACKS · GAPLESS · OVER BY 04:02").

- **What counts:** 2 seconds before track 1 (when there is a track), each track, and in 2-second mode 2 seconds between tracks. Lead-in and lead-out never count. An empty project is 00:00.
- **Known lengths only:** a track counts once its length is read, so the meter rises as reads finish. Error rows with a known length (too short, 5.1) count.
- **Units:** sectors of 1/75 s. Gapless runs tracks together and pads only the end of the last; 2-second mode pads the end of each track to a whole sector.
- **Rounding, in the user's safe direction:** used and "Over by" round up (so "Over by 00:00" can't appear), spare and track lengths round down.
- **Format:** `mm:ss`, minutes running past 59 as on a CD player ("84:02 / 80:00"), and `h:mm:ss` only when minutes would need three digits.
- The meter measures against a nominal 80-minute CD-R. The Burn dialog checks the real disc.

## Projects

- One window, one project. A saved project is named after its `.burn` file, without the extension. A project that has never been saved takes its name from its Album title, else it is "Untitled".
- A project may have an **Album title**, set in [Project properties](screens.md#project-properties-dialog) and burned to the disc as its CD-Text title. The header shows it in place of the name. Before the first save it names the project too (the title bar, the save prompt), but once the project has a file, changing the Album title never renames the file: "Summer mix.burn" with Album title "Road Trip '26" stays "Summer mix". A new project has none. It is trimmed, empty means none, and it must fit CD-Text (at most 80 characters, all Latin-1).
- A project may also have an **Album artist**, set in the same place under the same rules. It is the Track artist of every track that has none of its own. It never names the project.
- A track's **Track title** is the title the user typed, else its file's tag title, else the file's name. Its **Track artist** is the artist the user typed, else its file's tag artist, else the Album artist; it may have none. Both are typed in [Track details](screens.md#track-details-dialog). Typed text follows the Album title's rules, belongs to the track rather than the file (the same file added twice has two), and is kept when the file is read again.
- Adding, removing, reordering tracks, changing the gap mode, the Album title, the Album artist, or a track's typed title or artist mark the project changed: the title bar shows " •" after the name ("— Summer mix.burn •"). Saving clears it. Reading a track's file is not a change.
- Save is CTRL+S, File › Save or the Save button after the name in the title bar; all three do the same, even when nothing has changed.
- Save on a project that has never been saved acts as Save as. Save as suggests the project's name: "<Album title>.burn" before the first save, with the characters Windows doesn't allow in file names (`< > : " / \ | ? *`) removed and the spaces left around them closed up ("AC/DC: Live" suggests "ACDC Live.burn"), or "Untitled.burn" if there's no Album title or nothing is left; on a saved project, its file's name. It always ends the name in `.burn`.
- New, Open and closing the window (the close button, Alt+F4, the taskbar) with unsaved changes ask first: "Save changes to Summer mix?" with **Save** (primary), **Don't save** and **Cancel**. Save saves as Ctrl+S would (asking where for an untitled project), then carries on; Don't save carries on without saving. Open asks before its file dialog. Cancelling at any step (the prompt, Save as's dialog, Open's dialog after Don't save) leaves the project exactly as it was. Without unsaved changes nothing is asked.
- The file stores each track's path (relative to the `.burn` file when on the same volume, so a project folder can move), any title and artist the user typed for it, the gap mode, and the Album title and Album artist, if there are any. Text from tags is never stored: tag titles, tag artists and lengths are read again on every open, so a project opened from another computer shows missing files as error rows rather than stale lengths.
- A project from a newer Burnarr isn't opened: "This project was saved by a newer Burnarr". Nothing about the current project changes when an open fails.

## Adding tracks

- Every way of adding (Add tracks…, Add folder…, Ctrl/Cmd+O, a drop) appends to the end of the list, even when files are dropped onto rows. Within one add, files are sorted by path in natural order ("2 - x" before "10 - y"). Duplicates are allowed, silently.
- Folders (dropped, or picked with Add folder…) are searched recursively for audio files.
- Files that aren't audio (by extension) are skipped and reported in one dismissable `.alert--warn` per add, at the top of the body (below any error alert), naming at most three: "5 files skipped: not audio (cover.jpg, notes.txt, scan.pdf and 2 more)." One file reads "1 file skipped: not audio (cover.jpg)." The next add replaces the warning, or clears it if nothing was skipped. If everything was skipped and the list is empty, the warning sits above the empty state.
- The added tracks scroll into view. Adding never changes the selection, so the first drag after an add moves only the row grabbed.
- Rows appear at once and fill in as each file is read: filename and "--:--" in `text-dim` first, then the tag title (else the filename), the [Track artist](#projects) if there is one, and the length. Nothing waits for the reads; a reading row can be selected.

### Tracks that can't be burned

A track whose file can't go on the disc stays in the list as an **error row** (`.track-row--error`) and says why, in place of its file name:

| Problem | Reason | Length shown | Read again on window focus |
|---|---|---|---|
| File not found | "File not found · D:\Music\Summer\04 x.flac" (the path it looked for) | "--:--" | yes |
| The file can't be read | "Can't read this file" | "--:--" | yes |
| Under 4 seconds | "Shorter than 4 seconds, too short to burn" | real, rounded down | no |
| More than two channels | "5.1 audio isn't supported, only mono and stereo" | real | no |

- burnarr never fixes the audio itself: surround is rejected, not downmixed, and short tracks are never padded.
- Missing and unreadable files are read again each time the window gets focus back, so restoring a file in Explorer fixes its row. The row keeps its error until that read finishes.
- Error rows select, drag and remove like any other row, and their [details](screens.md#track-details-dialog) can be edited.
- While any exist, a non-dismissable `.alert--error` sits at the top of the body panel, above any skipped-files warning: "2 tracks can't be burned. Remove them, or fix their files." (one track: "1 track can't be burned. Remove it, or fix its file."). It goes when the last error row is fixed or removed.

### When Burn is off

Burn in the main window shows one reason at a time, the first that applies, in small `neon-warn` text just before the button (never only a tooltip). The same rule decides the Disc menu's Burn… item and Ctrl+B.

| Order | Case | Reason |
|---|---|---|
| 1 | No tracks | "Add tracks to burn" |
| 2 | A track's length is still being read | "Reading track lengths…" |
| 3 | Error rows, all with the same problem | "2 tracks are missing, remove or restore them", "Track 3 is too short to burn, remove it", "Track 5 can't be read, remove it or fix its file", "2 tracks are 5.1 audio, remove them" |
| 3 | Error rows with different problems | "3 tracks can't be burned, remove them or fix their files" |
| 4 | More than 99 tracks | "Over the 99-track limit, remove 3 tracks" ("remove 1 track") |
| 5 | Over 80:00 | "Over by 04:02, remove tracks to fit" |

- More than 99 tracks can be added; the footer's "N TRACKS" turns red and Burn is off until enough are removed.
- A track number in a reason is its row number ("Track 3"), named only when one track is at fault.
- Burn is not off for lack of a drive or blank disc: the Burn dialog explains those.

## Selecting, moving and removing

- The track list selects like a Windows listbox: click selects one row, Ctrl+click toggles a row, Shift+click selects the range from the last click, Ctrl+A selects every row.
- **Move up / Move down** take each selected track one place past its unselected neighbour. Selected tracks never swap with each other, and a block already at the edge stays put: moving 2, 3 and 6 up gives 1, 2 and 5. The selection follows the tracks.
- With nothing selected, the toolbar says "Select tracks to move" beside its buttons. At the top or bottom of the list, the move that can't happen is just disabled, with no text: the list shows why.
- **Remove** is immediate and never confirms, whatever the count, and never touches files. Afterwards the row that took the first removed row's place is selected, or the new last row if the removed rows were at the end.
- The keyboard has a focused row, separate from the selection, shown with the yellow focus ring while the keyboard is in use. Ctrl+↑/↓ move it without changing the selection; Ctrl+Space toggles it; Space previews it or pauses its preview.
- The track context menu starts with **Preview** (**Pause preview** while that row previews, shortcut readout SPACE), above the edit items. It acts on the right-clicked row, whatever else is selected.

## Drag and drop

- Files and folders dropped anywhere on the window are added to the end of the list; while files are dragged anywhere over the window, the dropzone turns cyan (`.is-over`), or the empty state's panel does when the list is empty. The cursor always shows copy; unsupported files are filtered after the drop. While a dialog or prompt is open (About, the save prompt, the Burn dialog) the project can't change: a drop is ignored and nothing lights.
- Rows reorder by dragging the row (the grip shows it's draggable). The lifted row uses `.is-dragging` and follows the cursor, translucent so it never hides where it will land; a dashed cyan drop line shows where it will land: above the row under the cursor, or below it once the cursor is past the row's middle. Letting go outside the list changes nothing.
- Dragging a selected row drags the whole selection, which lands as one block at the drop line in its list order (a scattered selection closes up). Dragging an unselected row selects it and drags only it, and so does dragging any row while every track is selected (as after Ctrl+A), since the whole list moved as one block would land where it was. The lifted row names how many tracks it carries when it's more than one ("3 TRACKS").
- Only row drags reorder. Files dragged in from outside never show the drop line, even over the rows: they're added at the end.
- Every drag action has a keyboard equivalent (see below).
- Unsupported files are skipped and reported once in an `.alert--warn`: "2 files skipped: not audio (cover.jpg, notes.txt)." See [Adding tracks](#adding-tracks).

## Keyboard

Use Ctrl on Windows and Linux, Cmd on macOS. Show shortcuts in menus as readouts. Every app action is in a menu (see [Main window](screens.md#main-window-track-list)); a disabled item's shortcut does nothing, and menu items carry no mnemonics or underlines in the MVP.

| Action | Shortcut |
|---|---|
| New project | Ctrl/Cmd+N |
| Open project | Ctrl/Cmd+Shift+O |
| Save | Ctrl/Cmd+S |
| Save as | Ctrl/Cmd+Shift+S |
| Project properties | Ctrl/Cmd+P, Alt+Enter |
| Add tracks | Ctrl/Cmd+O |
| Select previous / next track | ↑ / ↓ |
| Extend the selection up / down | Shift+↑ / Shift+↓ |
| Move the focused row without selecting | Ctrl/Cmd+↑ / Ctrl/Cmd+↓ |
| Toggle the focused row | Ctrl/Cmd+Space |
| Preview the focused row, or pause its preview | Space |
| Seek the preview 5 seconds back / forward (focus on the deck's scrubber) | ← / → |
| Seek the preview to the start / 5 seconds from the end (focus on the deck's scrubber) | Home / End |
| Select first / last track | Home / End |
| Move selected up / down | Alt+↑ / Alt+↓ |
| Remove selected | Delete / Backspace |
| Select all tracks | Ctrl/Cmd+A |
| Edit the selected track's title and artist ([Track details](screens.md#track-details-dialog)) | F2 / Enter (in the list) |
| Open Burn dialog | Ctrl/Cmd+B |
| Open the File, Edit, Disc or Help menu | Alt+F / Alt+E / Alt+D / Alt+H |
| Focus the menu bar (File, closed) | F10 |
| Move between menus / between a menu's items | ← → / ↑ ↓ |
| Run the highlighted menu item | Enter |
| Close dialog / menu (focus goes back) | Escape |
| Move between a dialog's controls (in the Burn dialog's setup: the chosen drive, write speed, Eject when done, Write CD-Text, Cancel, Burn) | Tab / Shift+Tab |
| Move between the track list, the deck's button, its scrubber and Burn | Tab / Shift+Tab |
| Press the focused button, tick the focused checkbox, open or close the focused dropdown | Enter / Space |
| Choose another drive (focus on a drive card), or the previous / next write speed (focus on the dropdown) | ↑ ↓ (and ← → between drive cards) |
| Close the window (asks to save changes) | Alt+F4 |

Not in the MVP: undo/redo (Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z) do nothing.

In the main window, Tab and Shift+Tab go round, in reading order, the track list, the deck's button, its scrubber and Burn, skipping the deck's button and Burn while they're off; Space and Enter press a focused button. Inside the list, arrow keys move between rows. Tab doesn't reach the title bar menus or the header actions: F10 and Alt+F/E/D/H open the menus, and every header action is also a menu item, most with a shortcut.

## Accessibility

Check every new UI against all of these.

- [ ] Every interactive element is a real `button`, `a`, `input`, `select`, or has the matching ARIA role and keyboard handling.
- [ ] Every hit target is at least 44×44px.
- [ ] Every icon-only control has an `aria-label`; decorative icons have `aria-hidden="true"`.
- [ ] The yellow focus ring is visible on every focusable element and never hidden.
- [ ] All text meets 4.5:1 (use the text tokens and signals only; see [Text](foundations.md#text)).
- [ ] State is never shown by colour alone: playing has the pause icon, errors have an icon and words, selected has the edge bar.
- [ ] Disabled controls have a written reason, linked with `aria-describedby` (except Move up and Move down at the ends of the list).
- [ ] Live changes that matter (burn progress, errors, capacity crossing a threshold) are announced through `role="status"`, `role="alert"` or `aria-live`.
- [ ] Everything works with the keyboard alone, including reordering.
- [ ] With `prefers-reduced-motion`, transitions are off.

## Voice and copy

Burnarr talks like a good tape deck manual: short, plain, a little warm. The retro is in the look, not in jokes.

- **Sentence case** everywhere, except `.label` text (uppercase via CSS, written in sentence case in the source), badges, and "BURN". Glossary terms the docs capitalise (Settings, Update, Release) are lowercase in UI copy like any other word: "Couldn't save settings", "Check for updates". Only the start of a title, label or menu item is capitalised, so the dialog's title and its menu item read "Settings" and "Settings…"; Burnarr is always capitalised.
- **Buttons are verbs**: "Add tracks", "Erase disc", "Back to project", "Save", "Close". Not "OK", "Yes", "Submit", "Not now".
- **Errors** say what happened and what to do, as a title and a body: "Burn failed at 61% · this CD-R can't be used" over "The drive ran out of audio to write (buffer underrun). Try a slower write speed or another disc." No blame, no codes unless there's nothing else (then `0xC0AA0301`: `0x` and 8 uppercase hex digits). Never show an error's raw text (an OS message, an HTTP status, a library's wording): map it to a sentence, and send the raw text to stderr.
- **Disabled reasons** say what will make it work: "Insert a blank CD-R in drive E:".
- **Numbers**: times as `mm:ss` with leading zeros (`04:17`, `61:24`; hours as `h:mm:ss`); speeds as `48×`; sizes in MB; percentages without decimals.
- **Separators**: a middle dot with spaces (` · `) between facts on one line.

### Terms

| Use | Not |
|---|---|
| project | compilation, session |
| track | song, file (except when talking about the file itself) |
| disc | CD (except when naming the type: CD-R, CD-RW) |
| drive | burner, device, recorder |
| burn | write, record (in UI labels; "writing" is fine for the progress phase) |
| preview | play, listen |
| blank disc | empty disc, new disc |
| erase | format, wipe |
