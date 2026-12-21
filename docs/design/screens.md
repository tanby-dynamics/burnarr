# Screens

The screens designed so far, region by region. Each follows the [window layout](patterns.md#layout) or [dialog](patterns.md#dialogs) pattern; this file records what is specific to it. The canvas source for each is in [`mockups/`](mockups/). [`mockups/Main.dc.html`](mockups/Main.dc.html) is not a screen: despite its name it is the **Foundations** board (colour, type, surface, space, icons). The main window's mockup, including its footer, title bar and error rows, is [`mockups/TrackList.dc.html`](mockups/TrackList.dc.html).

## Main window: track list

Source: [`mockups/TrackList.dc.html`](mockups/TrackList.dc.html)

The window the user spends their time in: build the project's track list, preview it, burn it.

| Region | Contents |
|---|---|
| Title bar | Logo, "BURNARR" wordmark, the [version](#title-bar-version) ("1.0.1 latest"), "— Summer mix.burn" (the project's file name; before the first save, its Album title, "— Road Trip '26", else "— Untitled") in muted text, followed by " •" while the project has unsaved changes ("— Summer mix.burn •"), then a Save button (`i-save` [title-bar button](components.md#title-bar-button), "Save project"), which does what CTRL+S does and is always on. Right: the [menu bar](components.md#menus) (File, Edit, Disc, Help), then the window controls. |
| Header | Label "AUDIO CD PROJECT" over the project's [Album title](#project-properties-dialog) (`type-title`) or, with none, the project name: the file's name without `.burn` ("Summer mix"), or "Untitled" until saved. Beside it, a pencil (`i-edit` [icon button](components.md#icon-buttons-and-toolbar-groups), "Project properties") opens Project properties. Right: **Add tracks…** (primary, add icon), **Add folder…** (secondary, folder icon), then a toolbar group: move up, move down, remove (red). The toolbar acts on the selected rows. With nothing selected, "Select tracks to move" sits beside the group in `type-small` muted text. At the top or bottom of the list, the move that can't happen is just disabled, with no text. |
| Body | Above the panel, the interrupted-burn warning once after a burn was cut off, then the skipped-files warning when the last add skipped files (dismissable [alerts](components.md#alerts), below any error alert). A panel holding the [track list](components.md#track-list-and-rows): column headers (blank over the preview button), `#`, (blank over the grip), Title, File, Length; one row per track, starting with its round preview button; the dropzone ("Drop audio files here · WAV, FLAC, MP3, OGG, AIFF") after the last row. Each row shows the [Track title](patterns.md#projects) (typed, else the file's tag title, else its filename) over the Track artist (typed, else the tag's, else the Album artist) in muted `type-small`. A track with no artist shows only its title, vertically centred; all rows have the same height. The length is `mm:ss`, rounded down. |
| Footer bar | One line, left to right. The [preview deck](components.md#preview-deck), which grows to fill the space: its 48px play/pause button, then its line of text over the elapsed readout, the scrubber and the total readout. It says "Preview stopped · click ▶ on any track" until something previews, "Previewing · Neon Highway — The Late Shift" or "Paused · …" while something does, and "Add tracks to preview" or "No tracks to preview yet" (beside a disabled button) when there's nothing to preview. Then the [capacity meter](components.md#capacity-meter) with its label, "N TRACKS · GAPLESS · 80 MIN CD-R" (or "· 2-SECOND GAPS"), and "used / 80:00", tick at 74:00. Clicking the label opens [Project properties](#project-properties-dialog), where the gap mode is set. Right: the [Burn button](components.md#the-burn-button), which opens the Burn dialog; when it's off, its reason sits just before it in `type-small` `neon-warn` text (see [When Burn is off](patterns.md#when-burn-is-off)). As the window narrows to its 960px minimum the deck's title cuts off first, with "…"; the scrubber never gets narrower than 120px. Past that the meter's label is cut short (never its readout) and Burn's reason wraps onto more lines. |

Adding tracks: **Add tracks…** and Ctrl+O open the system file dialog, picking several files, filtered to audio (`.wav .flac .mp3 .ogg .aif .aiff`). The chosen files go to the end of the list, sorted among themselves by path in natural order ("2 - x" before "10 - y"); the same file may be added twice. The added rows scroll into view; the selection stays as it was. **Add folder…** opens the system folder dialog and adds the audio files found in the chosen folder, searched recursively. Files and folders dropped anywhere on the window are added the same way. See [Adding tracks](patterns.md#adding-tracks).

Selecting, moving and removing: rows select as in a Windows listbox (click, Ctrl+click, Shift+click, Ctrl+A, and the keys in [Keyboard](patterns.md#keyboard)). Move up and Move down (the toolbar, Alt+↑/↓) take each selected track one place past its unselected neighbour; selected tracks never swap, and a block at the edge stays put (2, 3, 6 moving up gives 1, 2, 5). The selection follows the tracks. Rows also drag to a new place: dragging a selected row drags the whole selection, which lands as one block at the dashed cyan drop line in its list order; dragging an unselected row selects it and drags only it, as does dragging any row while every track is selected. The grabbed row lifts off the list under the cursor (`.is-dragging`), and says how many tracks it carries ("3 TRACKS") when it's more than one. Files dragged in from outside never show the drop line: they're added at the end. Remove (the toolbar, Delete, Backspace) is immediate and never asks, whatever the count, and leaves the files alone; afterwards the row that took the first removed row's place is selected, or the new last row. The keyboard's focused row shows the yellow focus ring. See [Selecting, moving and removing](patterns.md#selecting-moving-and-removing).

Saving and opening: Ctrl+S saves the project to its `.burn` file (on an untitled project it acts as Save as), Ctrl+Shift+S is Save as (the system save dialog, filtered to `.burn`, suggesting "<name>.burn", which before the first save is the Album title without the characters Windows doesn't allow in file names, else "Untitled.burn"; the name always ends in `.burn`), Ctrl+Shift+O opens a project (the system open dialog, filtered to `.burn`) and Ctrl+N starts a new, untitled one; `burnarr.exe some.burn` opens that file at launch. The File menu has each of them too. Saving clears the title bar's " •". An opened project's rows start as reading rows and are read again; missing files become "File not found" error rows. A file that can't be opened leaves the current project as it was and says why in a [prompt](components.md#prompts) titled "Couldn't open Summer mix.burn", whose body says what happened and what to do ("This project was saved by a newer Burnarr. Update Burnarr to open it.", "This file isn't a Burnarr project. Open a .burn file saved by Burnarr.", or that the file isn't there or can't be read) over the file's path, with one button, **Back to project**. A save that fails says so the same way in "Couldn't save Summer mix.burn" ("Burnarr isn't allowed to save there. Save the project somewhere else.", and so on), and the project stays unsaved. See [Projects](patterns.md#projects).

Menus: the title bar's menu bar draws its own dropdowns (`.menu`), each item a verb with "…" when it opens a dialog and its shortcut right-aligned as a readout. Every app action is in a menu:

| Menu | Items (shortcut) |
|---|---|
| File | New project (CTRL+N), Open project… (CTRL+SHIFT+O) · Save (CTRL+S), Save as… (CTRL+SHIFT+S), Project properties… (CTRL+P) · Add tracks… (CTRL+O), Add folder… · Settings… (CTRL+,), Exit (ALT+F4) |
| Edit | Select all (CTRL+A) · Track details… (F2) · Move up (ALT+↑), Move down (ALT+↓) · Remove (DEL, red) |
| Disc | Burn… (CTRL+B) |
| Help | About Burnarr… |

(· is a separator.) An item that's off is dimmed (`text-dim`) with its reason as a second line in `type-small` `neon-warn` text, the same words as the control it shares an action with: Track details… "Select one track to edit" (for none and for several), "Still reading this track"; Move up/down "Select tracks to move" (at the top or bottom of the list they're only dimmed, with no reason); Remove "Select tracks to remove"; Burn… the [one-reason rule](patterns.md#when-burn-is-off) ("Add tracks to burn"). Clicking it, Enter on it, or its shortcut does nothing. Exit closes the window like the close button, so it asks to save changes first. Save is always on (it acts as Save as on an untitled project). Alt+F, Alt+E, Alt+D and Alt+H open the menus with their first item highlighted; F10 highlights File without opening it; ←/→ move between menus, ↑/↓ between items (separators are skipped), Enter runs, Escape closes and gives focus back. Clicking a header opens its menu and clicking it again closes it; with a menu open, pointing at another header opens that one; clicking anywhere else closes it.

Track context menu: right-clicking a row opens Preview ("Pause preview" while that row previews; SPACE; it acts on the right-clicked row, and is off, with the row's reason under it, for a row being read ("Still reading this track") or whose file is missing ("File not found") or can't be read ("Can't read this file")), a separator, [Track details…](#track-details-dialog), a separator, Move up, Move down, a separator and Remove (red) at the pointer, with the Edit menu's shortcuts and reasons. Right-clicking an unselected row first selects only that row; right-clicking a selected row keeps the selection.
Unsaved changes: New (Ctrl+N), Open (Ctrl+Shift+O) and closing the window (the drawn close button, Alt+F4, File › Exit) first ask "Save changes to Summer mix?" (before the first save, the Album title, else "Untitled") in a [prompt](components.md#prompts) over the window: a warning icon and the question as a cyan title, then **Don't save**, **Cancel** and **Save** (primary, focused) at the bottom right. Save saves (Save as for an untitled project) and carries on; Don't save carries on; Cancel or Escape leaves everything as it was, as does cancelling Save as's dialog. Open's file dialog comes after the prompt. While the prompt is open, the scrim covers everything below the title bar, the menu bar and the app's shortcuts do nothing, and the title bar still drags, minimises and maximises the window.

States:

- **Empty project:** the panel shows the empty state ("No tracks yet", Add tracks…); the toolbar is off with "Select tracks to move". Burn is disabled: "Add tracks to burn".
- **Dragging files over the window:** the dropzone lights cyan wherever the cursor is; with no tracks, the empty state's panel lights instead.
- **Skipped files:** "5 files skipped: not audio (cover.jpg, notes.txt, scan.pdf and 2 more)." in a yellow warning at the top of the body, below the error alert if there is one, with a dismiss button; above the empty state if nothing was added.
- **Reading:** a row whose file is still being read shows the filename as its title and "--:--" as its length, both in `text-dim`. When the read finishes it switches to the tag title, tag artist and length. A typed title or artist, or the Album artist, shows from the start. A reading row can be selected like any other. Burn is disabled: "Reading track lengths…".
- **Interrupted burn:** when burnarr starts and finds that its last burn was cut off while the drive had the disc (a crash, a forced shutdown), a dismissable yellow warning in title-plus-body form sits at the top of the body, below the error alert if there is one: "The last burn was interrupted · that CD-R can't be used" over "If drive E: stays busy, eject the disc." It shows once: that burn's leftover audio is deleted as it's found.
- **Tracks that can't be burned:** each shows as an error row: red track number, the error icon before the title, and the red reason in place of the file name ("File not found · <path>", "Can't read this file", "Shorter than 4 seconds, too short to burn", "5.1 audio isn't supported, only mono and stereo"). No red fill. The length column shows the real length for too-short and 5.1 tracks, "--:--" otherwise. A non-dismissable error alert sits at the top of the body, above the panel and any skipped-files warning: "2 tracks can't be burned. Remove them, or fix their files." Missing and unreadable files are read again when the window gets focus back. Burn is disabled, naming the problem when all the error rows share it ("2 tracks are missing, remove or restore them"). See [Tracks that can't be burned](patterns.md#tracks-that-cant-be-burned).
- **Previewing:** the row's preview button, Space on the focused row or Preview in the track context menu plays the Track's file as it is (its own rate and channels, no conversion, no gaps); only one Track previews at a time. While sound comes out the row takes its magenta `.is-playing` look and its button shows ❚❚; paused, only the button keeps a magenta ring. At the end of the file the preview stops and the row goes back to normal: it never moves on to the next Track. Removing the Track, New, Open, opening the Burn dialog, its file going missing and closing the window stop it, without asking; moving Tracks, selecting, editing in Track details or Project properties, and minimising or losing focus don't. The [deck](components.md#preview-deck) in the footer shows the same preview: "Previewing · Neon Highway — The Late Shift" (just the title when there's no artist, following edits in Track details), the elapsed time as a magenta readout, the Track's length muted, and the scrubber filling; its button shows ❚❚ with the magenta glow and pauses and resumes the same preview as the row's button. Paused, it reads "Paused · …" with ▶, and the readouts and scrubber hold. Its ▶ while stopped previews the first selected Track that can be previewed, or else the first in the list; after a Track ends the deck forgets it. There's no Stop. The scrubber seeks (click, drag, or ←/→ and Home/End while it has focus), and a paused preview stays paused.
- **Preview failed:** no audio output, the output going away mid-preview, the file failing to decode partway, or the file gone or unreadable when it starts stop the preview with no prompt, and the row doesn't become an error row. The deck says what happened and what to do in `neon-error` text, with ▶ and the readouts as stopped: "Can't preview · no audio output found. Connect speakers or headphones.", "Can't preview · the audio output went away. Reconnect it and press ▶.", "Can't preview · Neon Highway stopped partway through. Replace its file if it's damaged.", "Can't preview · can't read Neon Highway. Its row says what's wrong." It stays until the next preview starts, even if nothing is left to preview (▶ is then off beside it).
Gap mode and capacity: the gap mode belongs to the project and is set in [Project properties](#project-properties-dialog) (Gapless for a new project); changing it marks the project changed, and the meter's label names it. The meter counts only tracks whose length is known, so it rises as reads finish, and counts the 2-second gaps when that mode is on. An empty project reads "00:00 / 80:00". See [Capacity](patterns.md#capacity).

- **Over capacity:** meter and readout red, the label's "80 MIN CD-R" becomes "OVER BY 04:02" in red, and Burn is disabled with the overage as its reason: "Over by 04:02, remove tracks to fit".
- **Over 99 tracks:** more can be added, but "N TRACKS" turns red and Burn is disabled: "Over the 99-track limit, remove 3 tracks".
- **No drive with a blank disc:** Burn stays enabled; the Burn dialog explains which drive needs what.

## Burn dialog

Source: [`mockups/BurnDialog.dc.html`](mockups/BurnDialog.dc.html)

Opened by the Burn button or Ctrl+B (only when Burn is on). Picks the drive and settings, then writes the disc, all in one in-window modal that changes phase. The project can't change while it is open: the main window's shortcuts, clicks and file drops do nothing until it closes.

| Region | Contents |
|---|---|
| Header | Flame icon and "Burn disc" (`.dialog__title--burn`); close button. |
| Summary well | [Album title](#project-properties-dialog), else the project name, and "N TRK · mm:ss · GAPLESS" (or "· 2-SECOND GAPS") as readouts; the time is the project's used capacity. |
| Drive picker | Legend "Choose a drive with a blank disc", then one [choice card](components.md#choice-cards) per drive: letter, drive name, disc detail ("Blank CD-R · 79:59" once the chosen disc has been read, "Tray empty", "Disc has data"…), [badge](components.md#badges): READY (lime), NO DISC (muted), NOT BLANK (yellow), NOT SUPPORTED (red), BUSY (yellow). Each drive's status is polled about every 2 s while setup shows, and only then. The first ready drive is chosen until the user picks one; an unready drive can still be picked, to see why. NEEDS ERASE, DISC FULL and the Erase checkbox are not in the MVP. |
| CD-Text note | Muted `.type-small` under the drive picker, only when there is [CD-Text to write](#cd-text) and Write CD-Text is ticked. One note at most: "This drive can't write CD-Text · titles and artists won't be on the disc" when the chosen drive takes only P and Q subcode; else "Some titles and artists will be shortened to fit on the disc" when they don't all fit. Neither turns Burn off. Each drive is asked at most once while the dialog is open, after its ready disc has been read, never while polling, and only when there is CD-Text to write and the box is ticked, so the first note can appear a moment later; a drive that doesn't say counts as one that can. |
| Options | Write speed (readout select: MAX, the default, then each speed the drive reports for the disc, fastest first, as "24×", the slowest marked "4× · safest"; choosing another drive goes back to MAX) beside two checkboxes, both ticked each time the dialog opens and never saved: Eject when done (it ejects only after a successful burn) and Write CD-Text (unticked, the disc is written without titles and artists, as for a project that has none; the way out for a drive or player that handles CD-Text badly). Not in the MVP: Verify after burning. Track gaps, the Album title and the Album artist are set in Project properties, so they aren't options here. |
| Footer | Left: the situation in muted text ("33:32 fits on this disc · 46:28 spare") or, in yellow, the reason Burn is off (see the table below). Right: Cancel, then Burn (compact). Burn is off while a reason shows. |

Footer reasons for the chosen drive (G: here), the first that applies:

| Badge | Case | Footer reason |
|---|---|---|
| (none) | No drives | Connect a drive that can burn CDs |
| (none yet) | Status not read yet | Checking drive G:… |
| NO DISC | Empty tray | Insert a blank CD-R in drive G: |
| NOT BLANK | Any disc with data (a burned audio CD reads as CD-ROM) | The disc in drive G: isn't blank · insert a blank CD-R |
| NOT SUPPORTED | Drive can't burn audio disc-at-once | Drive G: can't burn audio CDs · choose another drive |
| NOT SUPPORTED | DVD, BD, … | Drive G: holds a disc Burnarr can't burn to · insert a blank CD-R |
| NOT SUPPORTED | Upside down | The disc in drive G: is upside down · turn it label side up |
| NOT SUPPORTED | Write-protected | The disc in drive G: is write-protected · insert a blank CD-R |
| BUSY | Another app holds it | Drive G: is in use by Windows Media Player · close it to burn here ("another app" when Windows doesn't say which) |
| BUSY | Still finishing an earlier job | Drive G: is still finishing an earlier job · if it stays busy, eject the disc |
| READY | Reading the disc | Checking the disc in drive G:… |
| READY | The project doesn't fit | This disc holds 74:00 · the project needs 78:10 |
| READY | Reading the disc failed | Couldn't read the disc in drive G: · eject it and insert it again |

Choosing a ready drive reads what its disc really holds (its last possible lead-out start, plus track 1's 2-second pregap), which replaces the nominal 80:00: "holds" rounds down, "needs" and the used time round up, and spare rounds down.

### CD-Text

There is CD-Text to write when the project has an Album title, an Album artist, or any track with a typed or tagged title or artist. File names alone don't cause it. The disc gets the Album title and Album artist (blank when there is none, never the project's name) and each track's Track title and Track artist; a title that is only the file's name drops its extension ("03 denim heart"). Text CD-Text can't hold is adapted to it, and when it doesn't all fit, the longest texts are shortened. CD-Text never stops a burn.

### Phases

1. **Setup:** as above. With no drive at all, the picker reads "No drive that can burn CDs" and the footer says "Connect a drive that can burn CDs". Cancel and Escape close the dialog.
2. **Burning:** the body becomes the [burn progress](patterns.md#burning), and the Burn button is gone. It runs through these phases, each with its `.label`:
   - **Converting** (cyan `.progress--convert`, "CONVERTING TRACK 3 OF 8", percentage by tracks converted): every track is decoded into a temporary cache. The disc isn't touched yet.
   - **Preparing** (orange from here, "PREPARING", 0%): the drive readies the disc, until its first progress.
   - **Writing** ("WRITING LEAD-IN", "WRITING TRACK 4 OF 8", "WRITING LEAD-OUT"): the percentage of the whole job, lead-in and lead-out included; while a track is written, the current track readout ("04 · DENIM HEART") sits under the bar. A 2-second gap counts as part of the track after it.
   - **Finishing** ("FINISHING", 100%): the drive is closing the disc.

   From Preparing on, "Keep the computer awake and the drive closed. Cancelling now leaves an unusable CD-R." sits under the bar. The footer holds only Cancel (secondary); while Writing, once about a second of writing has been measured, its left side reads "Writing at 8× · about 2 min left" ("less than a minute left" under a minute) in muted text. The speed and time come from how fast the written LBA has moved over the last few seconds, never from the speed asked for or IMAPI's own time fields. Escape does nothing while burning; Cancel and its confirmation are described in [Burning](patterns.md#burning).
   - **Stopping** (after Cancel burn is confirmed): the bar and percentage hold, the label reads "STOPPING" and the line under the bar reads "Stopping… the drive may take a few minutes". The footer is empty and the window's close button is off until the drive lets go; then Failed.
3. **Done:** lime check-circle, "Disc ready", "8 tracks written on drive E:." When there was [CD-Text to write](#cd-text), Write CD-Text was ticked, and the disc was written without it, whether the drive takes only P and Q subcode or the CD-Text went wrong before the write began, a muted `.type-small` note under that reads "The titles and artists couldn't be written to the disc". With no note Burnarr still doesn't say they are on the disc, because it can't check. The footer button becomes "Back to project", which closes the dialog. No verify in the MVP.
4. **Failed:** one red alert (title-plus-body form): the title names the kind, the body says what happened, then what to do. The footer offers **Back to project** (secondary) and **Try again** (primary, focused), which goes back to setup with the drives polled and the disc read afresh; the next Burn reuses the converted cache, so it starts at Preparing. A track that couldn't be converted offers only **Back to project** (primary), and that track is an error row once the dialog closes.

   The kind is decided by whether the drive had started writing: before that the disc is untouched, after it the disc is ruined. Free temp space (every track's sectors × 2,352 bytes, in MB of 1,000,000) is checked before converting, and the disc's status and fit are checked again in Preparing, so a disc swapped since setup fails untouched.

   | Kind | Title |
   | --- | --- |
   | Disc untouched | Burn stopped · the disc wasn't touched |
   | Ruined in the tracks or lead-out | Burn failed at 61% · this CD-R can't be used (the percentage last shown) |
   | Ruined in the lead-in | Burn failed while writing the lead-in · this CD-R can't be used |
   | Ruined while finishing | Burn failed while finishing · this CD-R can't be used |
   | Cancelled | Burn cancelled · this CD-R can't be used |

   On a CD-RW, the ruined titles end "· this CD-RW needs erasing before it can be reused".

   | Disc untouched | Body |
   | --- | --- |
   | No disc | There's no disc in drive E:. Insert a blank CD-R and try again. |
   | Not blank | The disc in drive E: isn't blank. Insert a blank CD-R and try again. |
   | Upside down | The disc in drive E: is upside down. Turn it label side up and try again. |
   | Write-protected | The disc in drive E: is write-protected. Insert a blank CD-R and try again. |
   | Drive can't burn audio | Drive E: can't burn audio CDs. Choose another drive and try again. |
   | Not a CD | Drive E: holds a disc Burnarr can't burn to. Insert a blank CD-R and try again. |
   | Misfit | This disc holds 74:00 · the project needs 78:10. Insert an 80-minute CD-R, or remove tracks to fit. |
   | Another app | Drive E: is in use by Windows Media Player. Close it and try again. ("another app" when Windows doesn't name it) |
   | Busy | Drive E: is still finishing an earlier job. Wait a moment or eject the disc, then try again. |
   | Temp space | Burning needs 847 MB free on C: for temporary audio · 312 MB free. Free up space and try again. |
   | Temp files | Burnarr couldn't write its temporary audio. Free up space and try again. |
   | Disconnected | Drive E: was disconnected. Reconnect it and try again. |
   | Track missing | Couldn't read track 4, Song.flac: the file is missing. Find it or remove the track, then burn again. |
   | Track won't decode | Couldn't read track 4, Song.flac: the file is damaged or isn't audio Burnarr can read. Replace or remove the track, then burn again. |
   | Unknown error | The drive reported an error Burnarr doesn't recognise (0xC0AA0301). Check the drive and disc, then try again. |

   | Disc ruined | Body |
   | --- | --- |
   | Buffer underrun | The drive ran out of audio to write (buffer underrun). Try a slower write speed or another disc. |
   | Write error (and anything else) | The drive couldn't write to the disc. Try another disc, or a slower write speed. |
   | Disconnected | Drive E: was disconnected while writing. Reconnect it and use a new blank CD-R. |
   | Cancelled | Insert a new blank CD-R to burn again. |
   | Unknown error | The drive reported an error Burnarr doesn't recognise (0xC0AA0301). Try another disc, or a slower write speed. |

   Codes appear only for errors Burnarr doesn't recognise, as `0x` and 8 uppercase hex digits.

The converted audio stays cached while the dialog is open, so Try again skips converting, and is deleted when it closes. Audio an earlier run left behind is deleted when burnarr starts, except a burn another running burnarr is still using.

Closing the window while the dialog is open: in setup, Done or Failed it closes as usual (asking to save changes first). While converting it cancels the burn without asking, as Cancel does, then closes as usual. From Preparing on it asks first with a danger prompt, "Stop burning and close?" · "This CD-R will be unusable.", **Keep burning** (focused) and **Stop and close** (danger). Stop and close shows Stopping; the window closes once the drive lets go, after the save prompt if there are unsaved changes (Cancel there leaves the window open on Failed). See [Burning](patterns.md#burning).

## About dialog

Source: [`mockups/TrackList.dc.html`](mockups/TrackList.dc.html) (Help › About Burnarr…)

Help › About Burnarr… opens a [dialog](components.md#dialog) over the main window, with the usual scrim, inertness and focus rules ([Dialogs](patterns.md#dialogs)).

| Region | Contents |
|---|---|
| Header | Title "About Burnarr", cyan, no icon. |
| Body | The logo and the "BURNARR" wordmark at `type-display-xl` in `neon-cyan` with its soft glow, then "Version 0.1.0" (the app's version) in `type-small` muted text. Below, the label "LICENCE NOTICES" over a scrolling `.well` that fills the height the window leaves (160 to 440px). |
| Footer | **Close** (primary, focused when the dialog opens). |

The well's notices, in order: Burnarr's own licence (MIT); the SIL Open Font License for each bundled font (Audiowide, Chakra Petch, VT323); Symphonia's MPL-2.0, with a "Source code for symphonia-core 0.6.1: https://github.com/pdeljanov/Symphonia, and https://crates.io/crates/symphonia-core/0.6.1" line per crate; then every other dependency. Each notice is the crates it covers ("anyhow 1.0.100, gpui 0.3.0, …", `type-row-title`), their licence expressions (`type-small`, cyan), any source line (`type-small`, `text-body`) and the licence text (`type-small`, muted). Crates that ship the same licence text share one notice. The list is generated when the app is built, from the dependency tree, so a new dependency appears without anyone editing it.

Close or Escape closes the dialog and gives focus back to the main window.

## Settings dialog

File › Settings… (CTRL+,) opens a [dialog](components.md#dialog) over the main window, with the usual scrim, inertness and focus rules ([Dialogs](patterns.md#dialogs)). Settings are Burnarr's own preferences, kept apart from any project in `settings.json` (`%APPDATA%\Burnarr` on Windows).

| Region | Contents |
|---|---|
| Header | Title "Settings", cyan, no icon. `.dialog--sm`: it holds one option. |
| Body | One [checkbox](components.md#form-controls), "Check for updates when Burnarr starts", focused when the dialog opens. It shows the saved choice, ticked unless the user turned it off. |
| Footer | **Check now**, **Cancel**, then **Save** (primary). |

Changes apply on Save, which saves them and closes the dialog; Cancel or Escape closes it and drops them. If the save fails, a [prompt](components.md#prompts) titled "Couldn't save settings" says what went wrong in plain words (for example "Burnarr isn't allowed to write to its settings folder."), that Burnarr will use the new settings until it closes, and what to do ("Check that the folder isn't read-only, then try again."), with one button, **Back to settings**; the dialog stays open behind it, so Save can be tried again. The raw error goes to stderr only.

**Check now** checks for an Update by hand, whatever the checkbox says and even for the Skipped version. While it runs, the button reads "Checking…" and does nothing. Its answer is a prompt over the dialog, which stays open: the Update prompt with **Close** and **Download** only; "Burnarr 0.2.0 is the latest version" with **Close** when there's nothing newer (or no Release yet); or "Couldn't check for updates", with what went wrong and what to do next ("Burnarr couldn't reach GitHub. Check your internet connection, then try again."), and **Close**. No HTTP status or network error text is shown; those go to stderr.

## Project properties dialog

File › Project properties… (CTRL+P), Alt+Enter, the pencil beside the header's title and the capacity meter's label open a [dialog](components.md#dialog) over the main window, with the usual scrim, inertness and focus rules ([Dialogs](patterns.md#dialogs)). Like every app shortcut, these do nothing while a modal is open. It sets what belongs to the project itself, as opposed to its tracks.

| Region | Contents |
|---|---|
| Header | Title "Project properties", cyan, no icon. `.dialog--sm`. |
| Body | The **Album title** [field](components.md#form-controls), an `.input` holding the project's Album title, all of it selected, focused when the dialog opens. Empty means no Album title. Below it, the **Album artist** field, the same kind of `.input`; empty means no Album artist. Then the **Gap mode** as a radio group of keyless [choice cards](components.md#choice-cards): **Gapless** ("Each track runs straight into the next") and **2-second gaps** ("Two seconds of silence between tracks"), the project's mode chosen. Choice cards, not a segmented control, because nothing changes until Apply. Tab reaches the chosen card; the arrows move the choice. |
| Footer | **Cancel** (secondary), then **Apply** (primary). Never "OK". |

**Apply**, or Enter in either field, sets the Album title, the Album artist and the Gap mode and closes the dialog. Leading and trailing spaces are trimmed, and a title or artist that is empty once trimmed is none. It marks the project changed only if a value changed. **Cancel** or Escape closes it and changes nothing.

The Album title is written to the disc as its CD-Text title. It and the Album artist must fit CD-Text: at most 80 characters, all Latin-1 (ISO-8859-1, which covers Western European languages). Each problem is a field error under its own field, with the field's border red, shown once the user leaves the field or tries to apply, never while they're still typing it the first time; after that it follows each keystroke. While an error shows, Apply is off (dashed) and the error is its reason:

| Problem | Field error |
|---|---|
| Over 80 characters | "CD-Text titles are limited to 80 characters." |
| A character outside Latin-1 (the first one, named) | "CD-Text titles can't hold “★”. Use letters, digits and punctuation from Western European languages." (a control character is named by its code, "U+0009") |

In the Album artist's errors, "titles" reads "artists": "CD-Text artists are limited to 80 characters."

## Track details dialog

F2, Enter, a double-click on a row, and "Track details…" in the Edit and track context menus open a [dialog](components.md#dialog) over the main window, with the usual scrim, inertness and focus rules ([Dialogs](patterns.md#dialogs)). Like every app shortcut, these do nothing while a modal is open. It edits the [Track title and Track artist](patterns.md#projects) of one track, the selected one. The edits belong to the project: the audio file is never changed.

It is off, with the reason in the menus, when no track or several are selected ("Select one track to edit") and while the track is still being read ("Still reading this track"). Error rows can be edited. Ctrl+click, Shift+click and dragging a row never open it, however fast.

| Region | Contents |
|---|---|
| Header | Title "Track details", cyan, no icon. `.dialog--sm`. |
| Body | The **Title** [field](components.md#form-controls), all of it selected, focused when the dialog opens, then the **Artist** field. Each starts with the text the user typed before, else the file's tag. With neither it's empty. An empty field shows what it falls back to as its placeholder: the tag, else the file's name for the title and the Album artist for the artist (nothing if there isn't one). |
| Footer | **Cancel** (secondary), then **Apply** (primary). |

**Apply**, or Enter in either field, sets both and closes the dialog; the list shows them at once. Clearing a field goes back to the tag or fallback. Text the same as the tag isn't stored as typed, so the track keeps following its file; text typed before the file was given that tag stays stored until it's changed. It marks the project changed only if something changed. **Cancel** or Escape closes it and changes nothing. Either way focus goes back to the same row, so Enter, ↓, F2 moves on to the next track.

Typed text follows the Album title's rules, with the same field errors shown at the same times ([Project properties](#project-properties-dialog)); the artist's say "artists". A tag left as it is never shows an error, even one that breaks the rules.

When adapting a title or artist to CD-Text changes how it reads, the field's hint (`.field__hint`) says what will be written. It shows only when the project, with the text now in the fields, has [CD-Text to write](#cd-text), so never when there are only file names to go by. Typed text needs no adapting, so only tags and file names get one:

| Case | Hint |
|---|---|
| The tag has characters CD-Text can't hold, or is over 80 characters | "CD-Text will read “Don't ? Stop”" |
| The title comes from the file's name, which loses its extension | "CD-Text will read “03 denim heart”" |
| Nothing readable is left | "CD-Text can't hold this title, so it will be blank" ("this artist" for the artist) |

The hint doesn't account for shortening to fit the whole disc, which can cut typed text too; the Burn dialog's [CD-Text note](#burn-dialog) covers that.

A field error takes the hint's place. If a file is read again while the dialog is open, the placeholders and hints follow it and the fields keep their text.

## Update prompt

When Burnarr starts, it checks for an Update in the background (if Settings allow it) and, when one is found, says so in a [prompt](components.md#prompts). It waits while a modal is open (the Burn dialog, About, Settings, Project properties, Track details or another prompt), so it never interrupts a Burn. A failed check says nothing.

| Region | Contents |
|---|---|
| Header | "Burnarr 0.3.0 is available", info icon. |
| Body | "You have 0.2.0." |
| Footer | **Skip this version**, **Remind me later** (Escape), then **Download** (primary). |

Download opens the Release's page in the browser; Burnarr downloads and installs nothing itself. Skip this version saves the Skipped version, so later starts don't ask again until a newer Release comes out (the [title bar](#title-bar-version) still says an update is available); a failed save shows the "Couldn't save settings" prompt, with **Close**. Remind me later closes the prompt and saves nothing, so the next start tells again.

## Title bar version

The main window's title bar always shows the running version after the wordmark ([title-bar version](components.md#title-bar-version)). While "Check for updates when Burnarr starts" is on, it also says what the last check that worked found, at startup or by Check now:

| Last check | Title bar |
|---|---|
| None yet, still running, or none has worked | "1.0.1" |
| Nothing newer, or no Release yet | "1.0.1 latest" |
| An Update, even the Skipped version | "1.0.1 update available", linked to the Release's page in the browser |

With the setting off it shows only the version, even after Check now. Saving the setting takes effect at once, but turning it on doesn't start a check. A failed check leaves what the last one found.

## Screens not designed yet

When designing these, follow the [steps in the README](README.md#designing-a-new-ui) and add them here:

- More Settings (tabs: Burning, Audio, Drives), growing the Settings dialog.
- Erase disc confirm and progress.
- First-run / no drives found.
