# Burn disc-at-once through IMAPI2, from a fully converted cache

burnarr burns audio CDs through Windows' own IMAPI2, not a bundled burning program (cdrecord, cdrdao and similar). Both gap modes go through the raw disc-at-once writer (`IDiscFormat2RawCD`), with the disc image built by `IRawCDImageCreator`. Track-at-once (`IDiscFormat2TrackAtOnce`) always adds a 2-second gap that can't be turned off, so it can't burn gapless, and using one writer for both modes keeps a single code path. Every track is decoded and converted to sector-aligned CD audio in a temporary cache before anything is written, because a read or decode failure during the write ruins the disc.

## Considered Options

- **A bundled external burner.** Proven gapless support, but it means shipping and updating third-party executables and parsing their output. IMAPI2 is on every Windows machine since 7. The cost is our own unsafe COM, about 300 to 500 lines, since no Rust crate wraps IMAPI2.
- **Track-at-once for 2-second gaps, disc-at-once for gapless.** Two writers to test for no gain. Track-at-once stays a possible fallback for drives without raw disc-at-once, but the one drive probed supports it, so the MVP doesn't build it.
- **Streaming audio to the drive while writing.** Saves about 850 MB of temporary disk for a full disc, but a slow decode underruns the drive and a missing or damaged file is only found mid-write.

## Consequences

- **Gapless track boundaries move.** A disc track must be a whole number of 2,352-byte sectors (588 stereo samples). In gapless mode, each track's leftover samples carry over into the start of the next track, so a boundary on the disc can sit up to 1/75 s away from where the file ended, and only the last track is padded with silence. Padding each track instead would put up to 13 ms of silence at every boundary. The converter therefore can't treat tracks independently.
- **`DisableGaplessAudio` is set explicitly on every burn.** Microsoft Learn documents it backwards: FALSE is gapless, as the SDK IDL and a real burn confirm.
- **CD-Text is ours to encode.** IMAPI2 has no CD-Text API, so burnarr encodes it and feeds it through `AddSubcodeRWGenerator`, and drives limited to P and Q subcode burn without it.
- **Most burns now carry CD-Text.** Any typed or tagged title or artist causes it, where at first only an Album title did. The Write CD-Text checkbox in the Burn dialog is the way out for a drive or player that handles it badly: unticked, the burn makes the same IMAPI2 calls as a project with no CD-Text.
- **Blank discs only.** Disc-at-once refuses any disc with data on it, and a cancelled or failed write leaves the disc unusable.
- **Progress comes from the LBA.** On real hardware the progress event arrives only through `IDispatch::Invoke`, always says WRITING, and reports fixed time fields, so phases and the estimate are derived from `LastWrittenLba` and the track layout we computed.
