# IMAPI2 hardware probe

Throwaway probe for the wayfinder ticket [Probe IMAPI2 on a real drive](https://github.com/tanby-dynamics/burnarr/issues/13). This branch is never merged; the findings are in the ticket's resolution comment.

A standalone crate (not part of the burnarr workspace), `windows` 0.62.2:

- `cargo run -- status`: read-only report for every drive.
- `cargo run -- burn <drive-index> --yes [--gaps]`: burns a 1-minute, 3-track test disc through `IDiscFormat2RawCD`. The audio is one continuous 440 Hz tone, so a gap or click at a track change is audible. Every progress event goes to `%TEMP%\imapi2-probe\progress.csv`.
- `cargo run -- toc <drive-letter>`: reads the disc's table of contents.

Run 2026-12-15 on Windows 11 Pro 10.0.26300 with a MATSHITA UJ240AS (USB, firmware 1.03) and 80-minute CD-Rs.

## Logs

| File | What |
| --- | --- |
| `logs/status-blank-cdr.txt` | `status` with a blank CD-R |
| `logs/progress-run1-killed.csv` | First burn, killed ~9 s into the lead-in by a PowerShell pipeline cut-off (disc lost) |
| `logs/status-after-killed-burn.txt` | `status` 3 minutes after that kill: the drive still reports `0xC0AA0207` |
| `logs/burn-run2.txt` | Second burn, complete: console output |
| `logs/progress-run2.csv` | Second burn: every progress event |
| `logs/status-finished-audio-cd.txt` | `status` with the finished audio CD |
| `logs/toc-finished-audio-cd.txt` | `toc` of the finished audio CD |
