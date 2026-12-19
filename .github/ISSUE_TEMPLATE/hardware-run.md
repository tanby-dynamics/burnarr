---
name: Hardware run
about: Record a full or smoke run of the hardware burn checklist
title: "Hardware run: <full|smoke>, <drive>, <commit>"
labels: []
---

Steps, setup and expected results: [docs/testing/hardware-burn-checklist.md](https://github.com/tanby-dynamics/burnarr/blob/main/docs/testing/hardware-burn-checklist.md). Tick a step only when everything under it matched. For each step that didn't, open a bug issue with what you saw and link it beside the step.

## Setup

- **Run:** full / smoke (for PR #)
- **Drive and firmware:** <!-- e.g. MATSHITA UJ240AS, firmware 1.00 -->
- **Windows build:** <!-- winver, e.g. 11 24H2 26100.2894 -->
- **Disc brands:** CD-R: <!-- --> · CD-RW: <!-- -->
- **burnarr commit:** <!-- git rev-parse --short HEAD -->
- **Free sectors `F` on a blank CD-R (HW-04):** <!-- -->
- **Subcode taken (HW-04):** <!-- the `disc-info -- status` line -->

## Prerequisites and recording

- [ ] HW-01 Record the setup (**Smoke**)
- [ ] HW-02 Make the fixtures (**Smoke**)

## Setup badges

- [ ] HW-03 Empty tray: NO DISC
- [ ] HW-04 Blank CD-R: READY (**Smoke**)
- [ ] HW-05 Blank CD-RW: READY
- [ ] HW-06 Pressed audio CD: NOT BLANK
- [ ] HW-07 DVD: NOT SUPPORTED
- [ ] HW-08 Upside-down CD-R: observe (paste the `disc-info` output below)
- [ ] HW-09 The misfit, at the exact check

## Successful burns

- [ ] HW-10 Gapless tone burn (**Smoke**)
- [ ] HW-11 2-second-gap tone burn, with shutdown blocked
- [ ] HW-12 Full-length burn, with a second burnarr and `powercfg`
- [ ] HW-23 Gapless tone burn with titles and artists (**Smoke**)
- [ ] HW-25 Write CD-Text unticked (CD-RW)
- [ ] HW-24 The titles and artists in a CD-Text player (name the player, or say it wasn't done)

## NOT BLANK

- [ ] HW-13 The burned tone CD-R: NOT BLANK (**Smoke**)

## Ruinous steps

- [ ] HW-14 Cancel while writing, on a CD-R
- [ ] HW-15 Cancel while writing, on the CD-RW; it then needs erasing
- [ ] HW-16 Unplug during Converting: the disc is untouched
- [ ] HW-17 Unplug while writing: the disc is ruined

## Leaving burnarr and OS integration

- [ ] HW-18 Close during Converting
- [ ] HW-19 Cancel during Converting leaves the machine free to sleep (**Smoke**)
- [ ] HW-20 Close while writing (CD-RW)
- [ ] HW-21 Shut down anyway while writing (CD-RW)
- [ ] HW-22 Kill burnarr mid-write (CD-RW)

## Readings

<!-- HW-08's disc-info output, HW-12's write rates (start, middle, end), and anything else worth keeping. -->
