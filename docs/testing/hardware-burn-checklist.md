# Hardware burn checklist

Everything burnarr does is tested automatically against `FakeDrive` (`cargo test --workspace`). This checklist covers only what a real drive and a real Windows session can prove: that IMAPI2 returns the HRESULTs we mapped, that the disc plays, and that Windows' shutdown, sleep and taskbar hooks work. Each step names the `FakeDrive` scenario (or pure mapping test) it backs up, so a pass tells us that fake has been checked against hardware. Copy is checked once against the real state here, not exhaustively.

Why it's built this way: [#17](https://github.com/tanby-dynamics/burnarr/issues/17). Spec: [#18](https://github.com/tanby-dynamics/burnarr/issues/18) §8.

## When it runs

- **Full run**, every step, before each release (a tagged version).
- **Smoke run**, the steps tagged **Smoke**, on any PR that touches `burnarr-burn`'s `imapi` module, `burnarr-audio`'s conversion, or the Burn dialog's phases: the gapless tone burn without and with titles and artists (CD-Text), a cancel during Converting, and NOT BLANK on the disc the first burn made (HW-10, HW-23, HW-19, HW-13; a smoke run does HW-19 first, so its first CD-R is still blank), after the setup they need (HW-01, HW-02, HW-04). It uses 2 CD-Rs. The PR template has a checkbox for it.

Run the steps in order: later steps use the discs earlier ones made.

## Recording a run

Open an issue from the **Hardware run** template (`.github/ISSUE_TEMPLATE/hardware-run.md`). Fill in the header, tick each step that matches its expected result exactly, and for each one that doesn't, open a bug issue with what you saw (the `disc-info` output, a screenshot) and link it from the step. A step's expected result is everything listed under it.

## Hardware

- One USB drive, so it can be unplugged mid-burn (today a MATSHITA UJ240AS). Extra drives get the smoke subset when they're available.
- A full run uses about **5 blank 80-minute CD-Rs and 1 CD-RW**, plus a pressed (shop-bought) audio CD and a DVD. HW-25 and the ruinous steps run on the CD-RW, erased with Explorer's **Erase this disc** between steps. If it won't erase, record that as a finding and use a fresh CD-RW.
- Something that shows CD-Text, for HW-24: a car stereo, a hi-fi CD player, or another PC's drive known to read it. The disc plays without one; only HW-24 needs it.
- A real Windows machine, not a VM: the shutdown and taskbar steps need a real session.
- About 1.8 GB free on the system drive: the full-length fixtures take about 850 MB (the slow ones only about 3 MB) and a full-length burn caches as much again in `%TEMP%\burnarr`.

## Tools

- `cargo run --release -p burnarr-audio --example fixtures` writes the fixtures into `hardware-fixtures/` at the repo root (git ignores it; pass a folder to write elsewhere):
  - `tone/`: one continuous 440 Hz tone cut into three 20-second tracks: `01 tone.wav` (44.1 kHz), `02 tone 48k.flac` (48 kHz, so it's resampled), `03 tone.wav`. Each track is exactly 1,500 sectors. A gap or click at either boundary is audible.
  - `full-length/`: the tone carried on for 79:53 in eight 44.1 kHz WAVs (seven of 10:00, one of 9:53), and `09 misfit.wav` (5 seconds).
  - `slow/`: 72 minutes of silence in eight 9:00 FLACs at 191,999 Hz, a rate that's slow to resample.
  - `tone gapless.burn`, `tone 2-second gaps.burn`, `full length.burn` (79:55 used with track 1's pregap: 359,625 sectors), `full length misfit.burn` (the full-length tracks and the 5-second one: exactly 80:00, 360,000 sectors) and `slow to convert.burn` (72:02 used), for the steps that act during Converting: a release build converts it in about 30 seconds (measured on a Core Ultra 9 275HX), and `full length.burn` in about 2.
- `cargo run -p burnarr-burn --example disc-info -- status H` prints what IMAPI2 reads from drive H: (raw readings and HRESULTs), the status, badge, footer reason and card detail burnarr makes of it, the write speeds, the subcode types the drive takes for raw disc-at-once (`PqOnly`, `Cooked`, `Raw`) and so whether it can write CD-Text, and, when ready, the free sectors. `status` alone covers every drive.
- `cargo run -p burnarr-burn --example disc-info -- toc H` prints the disc's table of contents: each track's start LBA and the lead-out. Read-only.
- `cargo run -p burnarr-burn --example disc-info -- cdtext H` prints the disc's and each track's title and artist in its CD-Text, or says it has none. Read-only, but **run it only on a drive known to read CD-Text**: it can hang others until they're reconnected or Windows restarts, as it did the MATSHITA UJ240AS ([#52](https://github.com/tanby-dynamics/burnarr/issues/52)).
- burnarr itself: `cargo run --release`. Open a fixture project with Ctrl+Shift+O, burn with Ctrl+B.

Replace `H:` with your drive's letter throughout.

## Prerequisites and recording

### HW-01 Record the setup · **Smoke**

Fill in the run issue's header: drive model and firmware (Device Manager › DVD/CD-ROM drives › the drive › Details › Hardware Ids; the firmware revision ends the first id), Windows build (`winver`), disc brands, and the burnarr commit (`git rev-parse --short HEAD`, clean tree).

Expected: `cargo test --workspace` passes at that commit.

Backs: nothing; it makes the run reproducible.

### HW-02 Make the fixtures · **Smoke**

Run the `fixtures` example.

Expected: it prints each file and ends with `done:` and the folder; the folder holds `tone/` (3 files), `full-length/` (9 files), `slow/` (8 files) and the 5 `.burn` projects. Each project opens in burnarr with every track read (no error rows): the tone projects show 3 twenty-second tracks and 01:02 used, `full length.burn` shows 8 tracks and 79:55 used, `full length misfit.burn` 9 tracks and 80:00 used in yellow, `slow to convert.burn` 8 tracks and 72:02 used, Burn on.

Backs: `burnarr-audio`'s `fixtures` example tests (lengths, rates, the tone's continuity across the split).

## Setup badges (no burning)

Open `tone gapless.burn` and press Ctrl+B for the Burn dialog. Leave it open through these steps: it re-reads the drive about every 2 seconds.

### HW-03 Empty tray: NO DISC

Empty the tray. Run `disc-info -- status H`.

Expected: `disc-info` shows `IsRecorderSupported ERROR 0xc0aa0607`, `CurrentPhysicalMediaType ERROR 0xc0aa0202`, `MediaPhysicallyBlank ERROR 0xc0aa0202`, `status NoDisc`, `badge NO DISC`, write speeds `[]`. The Burn dialog's card for H: reads "Tray empty" with a NO DISC badge; the footer says "Insert a blank CD-R in drive H:" and Burn is off.

Backs: FakeDrive `DiscStatus::NoDisc` in `each_drive_shows_its_badge_and_the_chosen_ones_reason`; `an_empty_tray_is_no_disc_though_the_writer_calls_it_not_blank`.

### HW-04 Blank CD-R: READY · **Smoke**

Insert a blank CD-R. Wait for the badge to change (no more than about 2 seconds after Windows has read the disc), then run `disc-info -- status H` and write the free sectors `F` it prints in the run issue.

Expected: `status Ready { rewritable: false }`, `badge READY`, write speeds not empty, `subcode taken` a list that isn't an error (write it in the run issue: CD-Text needs `Raw` or `Cooked` in it), `F` about 359,821 (79:57.46). The card reads "Blank CD-R · 79:59" (the minutes in `F + 150`) with a READY badge; the footer says "01:02 fits on this disc · 78:57 spare" (the spare is `(F + 150 − 4,650) / 75` seconds, rounded down); Write speed offers MAX, then each speed fastest first, the slowest marked "· safest"; Eject when done and Write CD-Text are ticked; Burn is on.

Backs: FakeDrive `DiscStatus::Ready { rewritable: false }` with `with_free_sectors` and `with_write_speeds` in `the_first_ready_drive_is_chosen_and_its_disc_is_checked`, `write_speed_offers_max_then_each_speed_with_the_slowest_safest` and `drive_status_is_polled_about_every_two_seconds_while_setup_is_open`; `a_blank_cdr_is_ready`.

### HW-05 Blank CD-RW: READY

Insert the CD-RW (erase it first if it has anything on it).

Expected: `status Ready { rewritable: true }`; the card reads "Blank CD-RW · 79:5x"; Burn is on.

Backs: FakeDrive `DiscStatus::Ready { rewritable: true }` in `a_ruined_cd_rw_needs_erasing`; `a_blank_cdrw_is_ready_and_rewritable`.

### HW-06 Pressed audio CD: NOT BLANK

Insert a pressed audio CD.

Expected: `status NotBlank`, `badge NOT BLANK`; the card reads "Disc has data"; the footer says "The disc in drive H: isn't blank · insert a blank CD-R"; Burn is off.

Backs: FakeDrive `DiscStatus::NotBlank` in `each_drive_shows_its_badge_and_the_chosen_ones_reason`; `a_finished_audio_cd_is_not_blank`.

### HW-07 DVD: NOT SUPPORTED

Insert a DVD (blank or not).

Expected: `status NotSupported(Disc)`, `badge NOT SUPPORTED`; the card reads "Not a CD-R or CD-RW"; the footer says "Drive H: holds a disc Burnarr can't burn to · insert a blank CD-R"; Burn is off.

Backs: FakeDrive `DiscStatus::NotSupported(Unsupported::Disc)`; `a_dvd_is_a_disc_burnarr_cant_burn_to`.

### HW-08 Upside-down CD-R: observe

Insert a blank CD-R label side down. Nobody knows yet what IMAPI2 reports for it.

Expected: the status is never `Ready`. Record the whole `disc-info` output in the run issue and file it as a finding either way, unless it reads `NotSupported(UpsideDown)` with the card "Disc upside down" and the footer "The disc in drive H: is upside down · turn it label side up". Turn it over before going on.

Backs: FakeDrive `DiscStatus::NotSupported(Unsupported::UpsideDown)`; `upside_down_and_write_protected_discs_are_not_supported`, `unrecognised_errors_never_read_as_ready`.

### HW-09 The misfit, at the exact check

Close the dialog, open `full length misfit.burn`, insert a blank CD-R and press Ctrl+B.

Expected: the main window's capacity reads "80:00 / 80:00" in yellow and Burn is on there (the nominal check passes). In the Burn dialog, with `F` = 359,821, the footer says "This disc holds 79:59 · the project needs 80:00" and Burn is off. If `F + 150` is 360,000 or more on this brand, the misfit fits: record that as a finding (the step can't run on this disc), not a failure.

Backs: FakeDrive `with_free_sectors` in `a_disc_too_small_for_the_project_turns_burn_off`; `a_project_that_doesnt_fit_turns_burn_off`, `a_project_that_fills_the_disc_exactly_fits`.

## Successful burns

### HW-10 Gapless tone burn · **Smoke**

Open `tone gapless.burn` (it has no Album title or Album artist and its files have no tags, so it burns with no CD-Text), insert a blank CD-R, press Ctrl+B. Choose the slowest write speed ("· safest"), leave Eject when done and Write CD-Text ticked, and press Burn. Just before it finishes, bring another window to the front.

Expected:

- The phases run in order: "Converting track 1 of 3" to "3 of 3" (cyan bar), "Preparing", "Writing lead-in", "Writing track 1 of 3" to "3 of 3", "Writing lead-out", "Finishing", then Done: "3 tracks written on drive H:.".
- While writing, once a second has been measured, the footer reads "Writing at N× · less than a minute left", with N the chosen speed (±1).
- The taskbar button shows a green busy spinner while Converting and Preparing, a filling green bar while Writing, nothing once Done; it flashes once when the burn ends behind another window and stays highlighted.
- The drive ejects. Put the disc back in and run `disc-info -- toc H`: track 1 LBA 0, track 2 LBA 1500, track 3 LBA 3000, lead-out LBA 4500, every control `0x0`.
- Played in Windows (Media Player) and, when one is available, a standalone CD player: one steady tone for 60 seconds, with no click, gap or change at 0:20 and 0:40 as the tracks change.

Backs: FakeDrive `a_gapless_burn_runs_every_phase_in_order`, `burning_to_the_fake_drive_ends_on_done`, `the_drive_writes_at_the_chosen_speed`, `by_default_the_drive_writes_at_max_and_ejects_after_success`, `untagged_tracks_alone_write_no_cd_text`, `writing_carries_the_measured_speed_and_time_left_once_measured`, `the_desktop_follows_the_burn_from_converting_to_the_result`; `the_taskbar_button_spins_until_writing_then_shows_progress`, `the_result_flashes_the_taskbar_once_when_burnarr_is_in_the_background`; `the_image_puts_gapless_tracks_where_the_layout_says`; `burnarr-audio`'s conversion tests (the 48 kHz track).

### HW-11 2-second-gap tone burn, with shutdown blocked

Open `tone 2-second gaps.burn`, insert a blank CD-R, press Ctrl+B. Leave the speed at MAX and untick Eject when done. Open Start's power menu ready, press Burn, and as soon as the dialog shows "Preparing" choose **Shut down**.

Expected:

- Windows' "closing apps" screen lists burnarr with "Burning a CD · shutting down now leaves the disc unusable". Choose **Cancel**: you're back on the desktop and the burn carries on to Done: "3 tracks written on drive H:.".
- The disc stays in the drive. `disc-info -- toc H`: track 1 LBA 0, track 2 LBA 1650, track 3 LBA 3300, lead-out LBA 4800 (a 150-sector pregap before tracks 2 and 3).
- Played back, each track change has about 2 seconds of silence.

Backs: FakeDrive `two_second_gaps_pad_each_track_to_a_whole_sector`, `eject_unticked_leaves_the_disc_in`, `eject_when_done_can_be_unticked_and_isnt_remembered`; `the_image_puts_two_second_gap_tracks_where_the_layout_says`; `only_the_drive_holding_the_disc_blocks_shutdown`, `windows_may_end_the_session_unless_the_drive_has_the_disc`.

### HW-12 Full-length burn, with a second burnarr and `powercfg`

Open `full length.burn`, insert a blank CD-R, press Ctrl+B, leave the speed at MAX and press Burn. While it runs:

1. In an elevated terminal, run `powercfg /requests` during Converting, again while Writing, and again after Done.
2. At the start, middle and end of "Writing track N of 8", write the time and the footer's "Writing at N×" in the run issue.
3. While Writing, start a second burnarr (`target\release\burnarr.exe`), open `tone gapless.burn` there and press Ctrl+B.

Expected:

- `powercfg /requests` lists burnarr under SYSTEM during Converting and Writing, and nothing for burnarr after Done.
- The second burnarr's card for H: has a BUSY badge, "In use", and the footer says "Drive H: is in use by Burnarr · close it to burn here" (record the owner name `disc-info` shows if it differs). Burn is off there. Close the second burnarr.
- The speed rises across the program area as the drive allows (a CAV or zoned drive is faster at the end); the footer's time left counts down sensibly.
- Done: "8 tracks written on drive H:.". `disc-info -- toc H`: tracks start at LBA 0, 45000, 90000, 135000, 180000, 225000, 270000, 315000, lead-out at 359475.

Backs: FakeDrive `the_writing_percentage_rises_from_0_to_1`, `writing_carries_the_measured_speed_and_time_left_once_measured`, `DiscStatus::Busy(BusyReason::InUseBy(..))` in `each_drive_shows_its_badge_and_the_chosen_ones_reason`; `the_machine_stays_awake_from_burn_until_the_result`; `another_app_holding_the_drive_is_busy_and_named`.

### HW-23 Gapless tone burn with titles and artists · **Smoke**

Open `tone gapless.burn`, press Ctrl+P, set the Album title to `Road Trip '26` and the Album artist to `Various`, and Apply. Select track 1, press F2, set its title to `Closer` and its artist to `Mia`, and Apply. Leave tracks 2 and 3 as they are. Insert a blank CD-R, press Ctrl+B, leave Write CD-Text ticked and burn it as in HW-10. Don't save the project.

Expected:

- The summary well reads "ROAD TRIP '26". If `disc-info -- status H` lists only `PqOnly`, "This drive can't write CD-Text · titles and artists won't be on the disc" shows under the drives and Burn is still on; otherwise there's no such note.
- The burn runs and ends as in HW-10, and the disc plays and has the same table of contents (`disc-info -- toc H`) as HW-10's. This is what matters most: CD-Text must never cost a disc. If Done adds "The titles and artists couldn't be written to the disc", burnarr left the CD-Text out: expected with a `PqOnly` drive, otherwise write it in the run issue.

Write the `subcode taken` line and the drive in the run issue: with CD-Text, burnarr writes with `Raw` subcode where the drive takes it, though HW-10 uses `Cooked`.

Backs: FakeDrive `the_album_title_is_written_as_cd_text`, `typed_titles_and_artists_are_written_over_the_tags`, `the_album_artist_is_written_for_each_track_without_its_own`, `a_drive_that_cant_write_cd_text_burns_all_the_same_and_the_loss_is_reported`, `a_drive_that_cant_write_cd_text_says_so_and_still_burns`, `the_summary_well_shows_the_album_title`; `the_image_carries_raw_cd_text_in_the_lead_in_and_nowhere_else`, `cd_text_takes_raw_subcode_then_cooked_and_never_p_and_q_only`.

### HW-25 Write CD-Text unticked (CD-RW)

With HW-23's project still open (or set up again), insert the blank CD-RW, press Ctrl+B, untick Write CD-Text and burn.

Expected:

- With the box unticked there's no CD-Text note under the drives, whatever the drive takes.
- The burn ends on Done with no note about titles and artists. `disc-info -- toc H` is the same as HW-10's, and the disc plays (in a drive or player that reads CD-RW).
- Press Ctrl+B again: Write CD-Text is ticked.

Backs: FakeDrive `with_write_cd_text_unticked_none_is_written_and_none_is_missed`, `write_cd_text_can_be_unticked_and_isnt_remembered`, `with_write_cd_text_unticked_the_drive_gets_none`.

### HW-24 The titles and artists in a CD-Text player

Play the discs from HW-23, HW-10 and HW-25 in something that shows CD-Text (HW-25's only if it reads CD-RW). A drive known to read CD-Text will do, with `disc-info -- cdtext`; never try that on any other drive (see Tools).

Expected: HW-23's disc shows these (some players show capitals only), and HW-10's and HW-25's show no titles or artists.

| | Title | Artist |
|---|---|---|
| Disc | Road Trip '26 | Various |
| Track 1 | Closer | Mia |
| Track 2 | 02 tone 48k | Various |
| Track 3 | 03 tone | Various |

Skip HW-23's part if the drive takes only `PqOnly`. Nobody has yet seen burnarr's CD-Text read back, so record the result and the player either way. With no such player, say the check wasn't done.

Backs: FakeDrive `the_album_title_is_written_as_cd_text`, `the_album_artist_is_written_for_each_track_without_its_own`, `untagged_tracks_alone_write_no_cd_text`; `cd_text.rs`'s encoder tests.

## NOT BLANK (burned discs)

### HW-13 The burned tone CD-R: NOT BLANK · **Smoke**

Insert the CD-R from HW-10 with the Burn dialog open.

Expected: `disc-info` shows `CurrentPhysicalMediaType 1` (CD-ROM) and `status NotBlank`; the card reads "Disc has data" with a NOT BLANK badge; the footer says "The disc in drive H: isn't blank · insert a blank CD-R"; Burn is off. The CD-Rs from HW-11 and HW-12 read the same (full run).

Backs: FakeDrive `DiscStatus::NotBlank`; `a_finished_audio_cd_is_not_blank`.

## Ruinous steps

Use `full length.burn` for these, except HW-16: it writes long enough to act mid-write. Every step after HW-14 runs on the CD-RW: erase it in Explorer (right-click the drive › **Erase this disc**) before each one, and check it reads READY "Blank CD-RW" again.

### HW-14 Cancel while writing, on a CD-R

Burn to a blank CD-R. While "Writing track 1 of 8", press Cancel.

Expected: the confirm "Cancel this burn?", "Cancelling leaves this CD-R unusable.", with **Cancel burn** (red) and **Keep burning** (focused). Keep burning carries on. Cancel again and choose Cancel burn: the dialog shows "Stopping" until the drive lets go (seconds, not minutes), then "Burn cancelled · this CD-R can't be used", "Insert a new blank CD-R to burn again." Afterwards `disc-info` shows `ExclusiveAccessOwner` empty and the status isn't BUSY.

Backs: FakeDrive `with_delay` in `cancel_while_writing_asks_then_stops_and_fails_cancelled`, `keep_burning_carries_on_to_done`, `cancelling_while_writing_stops_the_slow_drive_at_its_next_progress_event`; `a_write_burnarr_cancelled_fails_as_cancelled_whatever_the_drive_says`, `once_cancelled_the_next_event_cancels_the_write`.

### HW-15 Cancel while writing, on the CD-RW; it then needs erasing

Burn to the blank CD-RW, cancel while writing as in HW-14.

Expected: "Burn cancelled · this CD-RW needs erasing before it can be reused". Back in setup, the CD-RW reads NOT BLANK, "Disc has data". After Explorer's Erase this disc it reads READY, "Blank CD-RW".

Backs: FakeDrive `a_ruined_cd_rw_needs_erasing` (job and failure copy); `not_physically_blank_is_not_blank`.

### HW-16 Unplug during Converting: the disc is untouched

Erased CD-RW in. Burn `slow to convert.burn`, and unplug the drive's USB cable while the dialog says "Converting track N of 8", whichever track it's on. Converting lasts about 30 seconds; if "Preparing" already shows, leave the cable in and cancel instead, then erase the CD-RW and start the step again.

Expected: converting carries on to track 8, then the Failed screen: "Burn stopped · the disc wasn't touched", "Drive H: was disconnected. Reconnect it and try again." with Try again. Reconnect: the CD-RW still reads READY "Blank CD-RW".

Backs: FakeDrive `unplug` in `a_drive_unplugged_while_converting_fails_untouched_as_disconnected` and `a_drive_unplugged_while_preparing_fails_untouched_as_disconnected`; `a_drive_that_vanished_reads_as_disconnected`, `writing_to_a_drive_that_isnt_there_leaves_the_disc_untouched`, `imapi_errors_map_to_drive_errors` (`Disconnected`). If the body says "Drive H: holds a disc Burnarr can't burn to" instead, the drive vanished with an HRESULT burnarr doesn't know: record the `disc-info -- status H` output while it's unplugged.

### HW-17 Unplug while writing: the disc is ruined

Erased CD-RW in. Burn, and unplug the drive while "Writing track 2 of 8".

Expected: "Burn failed at N% · this CD-RW needs erasing before it can be reused" with N the last percentage shown, and "Drive H: was disconnected while writing. Reconnect it and use a new blank CD-R." Record the HRESULT if the body names an unrecognised code instead.

Backs: FakeDrive `failing_at` in `a_drive_failure_mid_write_ruins_the_disc`, `a_disc_ruined_mid_program_names_the_percentage_last_shown`; `write_errors_map_to_drive_errors`, `a_failure_once_write_media_started_ruins_the_disc`.

## Leaving burnarr and OS integration

### HW-18 Close during Converting

No disc is written, so any blank disc will do. Open `slow to convert.burn`, change the gap mode to 2-second gaps in Project properties (Ctrl+P; so there are unsaved changes), Burn, and close the window (×, or Alt+F4) while the dialog says "Converting track N of 8", whichever track it's on. If "Stop burning and close?" appears, Converting had already ended: choose **Keep burning**, because the drive already has the disc and stopping would ruin it. Let the burn finish (it makes a silent disc), then repeat the step with another blank.

Expected: no "Stop burning and close?" confirm. The dialog goes back to setup and the "Save changes to slow to convert?" prompt appears; Don't save closes burnarr. `%TEMP%\burnarr` holds no cache folder afterwards, and the disc still reads READY.

Backs: FakeDrive `closing_while_converting_cancels_without_asking_then_asks_to_save`, `stopping_while_converting_ends_before_the_drive_is_touched`, `cancel_while_converting_goes_back_to_setup_without_asking`.

### HW-19 Cancel during Converting leaves the machine free to sleep · **Smoke**

No disc is written, so any blank disc will do (a smoke run does this step before HW-10, on the blank CD-R that HW-10 then burns: Converting never touches the disc). Burn `slow to convert.burn`, press Cancel while the dialog says "Converting track N of 8", whichever track it's on, then Cancel again to close the dialog. Run `powercfg /requests` in an elevated terminal.

If "Cancel this burn?" appears, Converting had already ended: choose **Keep burning**, because the drive already has the disc and cancelling would ruin it. Let the burn finish (it makes a silent disc), then repeat the step with another blank CD-R, which HW-10 then burns in a smoke run.

Expected: Cancel goes straight back to setup (no confirm); `powercfg /requests` lists nothing for burnarr; the taskbar button is clear.

Backs: `the_machine_stays_awake_from_burn_until_the_result`, FakeDrive `cancel_while_converting_goes_back_to_setup_without_asking`.

### HW-20 Close while writing (CD-RW)

Erased CD-RW in. Burn `full length.burn`, and close the window while "Writing track 1 of 8".

Expected: the confirm "Stop burning and close?", "This CD-R will be unusable.", with **Stop and close** and **Keep burning**. Keep burning carries on. Close again and choose Stop and close: the close button dims, the dialog shows "Stopping", and burnarr exits once the drive lets go (after any save prompt). The next launch shows no interrupted-burn alert; the CD-RW reads NOT BLANK and `ExclusiveAccessOwner` is empty.

Backs: FakeDrive `closing_while_writing_asks_and_keep_burning_carries_on`, `stop_and_close_waits_for_the_drive_then_closes`; `the_drives_letter_is_marked_while_it_has_the_disc_and_unmarked_after`.

### HW-21 Shut down anyway while writing (CD-RW)

Save your work elsewhere first. Erased CD-RW in. Burn `full length.burn`, and while Writing choose Start › Shut down, then **Shut down anyway** on Windows' closing-apps screen.

Expected: burnarr is gone within a few seconds and Windows shuts down. After starting the machine and burnarr again, the main window shows "The last burn was interrupted · that CD-R can't be used", "If drive H: stays busy, eject the disc." until dismissed; `%TEMP%\burnarr` is empty. The drive may need ejecting before the CD-RW reads NOT BLANK. Signing out instead of shutting down behaves the same (full run, optional).

Backs: FakeDrive `a_session_that_ends_mid_write_cancels_the_burn`, `a_session_ending_mid_write_cancels_and_the_handle_lets_go_without_waiting`; `a_session_that_ends_anyway_ends_the_running_burn`; `a_marker_reports_the_interrupted_burns_drive_then_goes_with_its_folder`, `an_interrupted_burn_is_reported_until_dismissed`.

### HW-22 Kill burnarr mid-write (CD-RW)

Erased CD-RW in. Burn `full length.burn`, and while Writing end burnarr in Task Manager (End task).

Expected: start burnarr again: the interrupted-burn alert shows (a kill and a forced shutdown leave the same marker). Open the Burn dialog while the drive is still finishing: `disc-info` reads `0xc0aa0207`, the card has a BUSY badge, "In use", and the footer says "Drive H: is still finishing an earlier job · if it stays busy, eject the disc". Eject the disc and put it back: the BUSY badge clears (NOT BLANK).

Backs: FakeDrive `DiscStatus::Busy(BusyReason::Finishing)` in `each_drive_shows_its_badge_and_the_chosen_ones_reason`; `a_drive_still_finishing_a_killed_burn_is_busy`; `a_running_burns_cache_is_left_alone`, `leftover_caches_are_deleted`.

## Only checked against FakeDrive

These can't be produced on demand with real hardware, so only the automated tests cover them: a write-protected disc, a drive without raw disc-at-once, a drive that takes only P and Q subcode, titles and artists shortened to fit, a buffer underrun, a write error, an unknown HRESULT, too little temp space, and a track that's missing or won't decode.
