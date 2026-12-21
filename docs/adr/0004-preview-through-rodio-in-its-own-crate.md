# Preview through rodio, in its own engine crate

Previewing a Track plays its audio file as it is, decoded by `burnarr-audio`'s Symphonia readers, through rodio with rodio's own decoders turned off. All of it lives in a new engine crate, `burnarr-preview`, behind a `Previewer` seam with an always-compiled `FakePreviewer`, like `DriveList` and `FakeDrive`, so tests never open an audio device. rodio gives pausing, seeking and a playback position on every platform's native output (WASAPI on Windows), which keeps the cross-platform aim without our own mixer. The preview plays the source file, not the converted CD audio, so it starts at once with no conversion and no Cache.

## Considered Options

- **cpal directly.** One layer lower than rodio: we would write our own sample queue, pausing, seeking and sample-rate handoff to the device.
- **Raw WASAPI behind `cfg(windows)`.** No new dependency, but nothing for the other platforms Burnarr means to reach, and the most code.
- **rodio's own decoders.** These would decode differently from what `burnarr-audio` reads and burns. Symphonia stays the one decoder, so a file that previews is a file Burnarr can read.
- **Inside `burnarr-audio`.** That would give the conversion crate an audio device dependency that burning never uses.
