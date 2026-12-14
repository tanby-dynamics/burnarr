# Rust audio decoding and conversion to CD audio

Research for [#4](https://github.com/tanby-dynamics/burnarr/issues/4), checked on 2026-12-15.

**Question:** Which Rust libraries decode WAV, FLAC, MP3, OGG (Vorbis) and AIFF, read their tag titles, and convert the result to CD audio (44.1 kHz, 16-bit, stereo)?

## Answer in brief

| Job | Crate | Version (2026-12-15) | Licence |
|---|---|---|---|
| Demux and decode all five formats; exact frame counts | `symphonia` | 0.6.1 (2026-08-13) | MPL-2.0 |
| Tag titles (fills Symphonia's WAV `id3 ` gap) | `lofty` | 0.26.0 (2026-12-05) | MIT OR Apache-2.0 |
| Sample-rate conversion | `rubato` | 5.1.1 (2026-12-10) | MIT OR Apache-2.0 |
| TPDF dither, 16-bit quantisation, channel mapping | hand-written, about 30 lines | – | – |

Cargo line that covers exactly the five formats (MP3 and AIFF are **off by default**):

```toml
symphonia = { version = "0.6.1", default-features = false, features = ["wav", "aiff", "pcm", "flac", "mp3", "ogg", "vorbis", "id3v1", "id3v2", "ape", "opt-simd"] }
lofty = "0.26.0"
rubato = "5.1.1"
```

This set resolves and builds on the pinned toolchain (Rust 1.100.1). Symphonia's MSRV is 1.85.

Two findings matter most for the decisions downstream:

1. **Symphonia 0.6.1 drops the end of an MP3 that has no Xing/Info/VBRI header.** It estimates the length from the first 16 frames and then trims every packet past that estimate. This is open upstream as [Symphonia#638](https://github.com/pdeljanov/Symphonia/issues/638). Burnarr needs a workaround (below) and a test file for it.
2. **`IDiscFormat2TrackAtOnce::AddAudioTrack` always adds a 2-second gap.** Gapless burning has to go through `IRawCDImageCreator` (disc-at-once). See [IMAPI2 notes](#imapi2-input-format-context-for-9).

## 1. Symphonia's coverage of the five formats

Symphonia's tables are the same in the v0.6.1 README and on `main` ([README](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/README.md)):

| Format | Demuxer / codec | Status | Gapless | Feature | On by default |
|---|---|---|---|---|---|
| WAV | `symphonia-format-riff` + PCM | Excellent | Yes | `wav`, `pcm` | Yes |
| AIFF / AIFF-C | `symphonia-format-riff` + PCM | Great | Yes | `aiff` | **No** |
| FLAC | `symphonia-bundle-flac` | Excellent | Yes | `flac` | Yes |
| MP3 | `symphonia-bundle-mp3` | Excellent | Yes | `mp3` | **No** |
| OGG Vorbis | `symphonia-format-ogg` + `symphonia-codec-vorbis` | Great / Excellent | Yes | `ogg`, `vorbis` | Yes |

[`symphonia/Cargo.toml` at v0.6.1](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia/Cargo.toml) confirms the defaults: `default = ["opt-simd", "all-meta", "adpcm", "flac", "mkv", "ogg", "pcm", "vorbis", "wav"]`, with the comment "Only royalty-free open standard codecs and formats are enabled by default." It does not say why MP3 is left out. (The README lists Opus and WavPack as default `Yes`, but the Cargo features do not exist yet; this is irrelevant to burnarr.)

0.6 is a breaking redesign of 0.5 ([0.6.0 release notes](https://github.com/pdeljanov/Symphonia/releases/tag/v0.6.0), [migration guide](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/docs/guides/migration/0p6.md)). Examples and blog posts written for 0.5 (`CodecParameters::n_frames`, `FormatOptions::enable_gapless`, `StandardTagKey`) no longer compile. In 0.6, timing lives on `Track` (`num_frames`, `duration`, `delay`, `padding`), gapless is `AudioDecoderOptions::gapless` (on by default), and tags are `Tag { raw, std: Option<StandardTag> }`.

### AIFF: no longer a gap, with small caveats

- The AIFF reader parses `COMM`, `SSND`, `MARK`, `COMT`, `APPL`, the text chunks `NAME`/`AUTH`/`(c) `/`ANNO`, and an `ID3 ` chunk ([`aiff/chunks.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-format-riff/src/aiff/chunks.rs), lines ~490–496).
- AIFF-C compression types: `none`, `sowt`, `twos`, `in24`, `in32`, `23ni`, `fl32`, `fl64`, `alaw`, `ulaw`, `raw `. Anything else is `unsupported_error` (same file, lines ~276–287).
- Open issues: block-aligned sound data (`blockSize != 0`) is not supported ([#492](https://github.com/pdeljanov/Symphonia/issues/492)). An AIFF that ffmpeg wrote to a pipe is refused ([#633](https://github.com/pdeljanov/Symphonia/issues/633)). The probe can falsely match a RIFF/FORM header embedded in an unsupported container such as `.ape`, and output white noise ([#631](https://github.com/pdeljanov/Symphonia/issues/631)). Since burnarr only accepts the five extensions, #631 matters only for mislabelled files.

### MP3 gapless trimming: supported, but see the truncation bug

- If the first frame holds a Xing/Info tag with a LAME extension, the demuxer reads the encoder delay and padding. For `LAME`, `Lavf` and `Lavc` encoders it adds the 529-sample decoder delay (`delay = 528 + 1 + enc_delay`). It sets `track.delay`, `track.padding` and `track.num_frames` (total minus delay and padding) ([`demuxer.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-bundle-mp3/src/demuxer.rs), lines ~431–449, ~848–856).
- The decoder then trims the leading delay (negative PTS) and anything past `num_frames`, while `AudioDecoderOptions::gapless` is on (migration guide, "Packet" and "Decoder" sections).
- A VBRI (Fraunhofer) header gives a frame count, but the delay is not used (`let _delay = ...`), so VBRI files are not trimmed at the start.
- 0.6.1 fixed Xing/VBRI tags being ignored when the frame has a CRC, and a bug where silent sections were not decoded ([v0.6.1 release](https://github.com/pdeljanov/Symphonia/releases/tag/v0.6.1); [#516](https://github.com/pdeljanov/Symphonia/issues/516), [#540](https://github.com/pdeljanov/Symphonia/issues/540)).

**The bug ([#638](https://github.com/pdeljanov/Symphonia/issues/638), open, filed 2026-12-03 against 0.6.1 and `main`).** With no Xing/Info/VBRI header, `estimate_num_mpeg_frames` averages the first 16 frames (or 16 KiB) and divides the file length by that average. The result is then stored as `num_frames`, and `next_packet` passes it to `PacketBuilder::trimmed_dur`, so the decoder trims every packet past the estimate. The issue reports 0.47 s lost from a 6 s VBR file, and the last frame lost from a CBR 160 kbit/s file whose frames alternate between 522 and 523 bytes. A follow-up comment reports CBR files from LAME 3.99.5 `-p` affected. A related case: two encodes joined together, each with its own Xing frame, lose the second encode.

**Workaround (inferred from the source, not stated upstream; verify with test files):** after probing an MP3, if `track.delay` is `None` there was no LAME tag, so there is nothing to trim at the start. Decode that file with `AudioDecoderOptions { gapless: false, .. }`. That turns off end trimming too, so no real audio is dropped. Files with a LAME tag keep gapless on and are exact. Also count such files' frames by scanning packets (below) instead of trusting `num_frames`.

A side note from the source: in `PacketBuilder::trimmed_dur` ([`symphonia-core/src/packet.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-core/src/packet.rs)) the returned `dur` subtracts the builder's old `self.trim_start`/`self.trim_end` rather than the newly computed values. As far as I can read, `Packet::dur` is therefore the untrimmed block duration, which contradicts the migration guide ("The duration of a packet excludes frames that will be discarded"). Don't rely on `Packet::dur` for exact counts; use `num_frames`, or sum `block_dur()` and subtract `delay`/`padding` yourself.

## 2. Reading tag titles

### Symphonia

Each reader maps the format's title field to `StandardTag::TrackTitle`:

| Format | Where the title comes from in Symphonia 0.6.1 | Source |
|---|---|---|
| MP3 | ID3v2 `TIT2`, ID3v1, APEv1/v2 (features `id3v2`, `id3v1`, `ape`) | README "Tags" table |
| FLAC | Vorbis comment `TITLE` ("Perfect") | README; `symphonia-metadata/src/embedded/flac.rs` |
| OGG Vorbis | Vorbis comment `TITLE` ("Perfect") | README |
| AIFF | `NAME` text chunk → `TrackTitle`; `ID3 ` chunk → ID3v2 revision | [`aiff/chunks.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-format-riff/src/aiff/chunks.rs) line ~440, [`aiff/mod.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-format-riff/src/aiff/mod.rs) lines ~174–206 |
| WAV | `LIST`/`INFO` `INAM` (and `TITL`) → `TrackTitle` | [`wave/mod.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-format-riff/src/wave/mod.rs) lines ~130–137, [`embedded/riff.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-metadata/src/embedded/riff.rs) |

**Gap:** the WAV reader registers only `fmt `, `LIST`, `fact` and `data` ([`wave/chunks.rs`](https://github.com/pdeljanov/Symphonia/blob/v0.6.1/symphonia-format-riff/src/wave/chunks.rs) lines ~635–638). It does not read an `id3 `/`ID3 ` chunk, which is where tag editors such as Mp3tag and foobar2000 usually put WAV titles. The helper `read_riff_id3_chunk` exists and AIFF uses it; WAV does not.

Metadata can come from two places: the probe (for example a leading ID3v2 tag on an MP3), which is queued to the format reader ([0.6.0 notes](https://github.com/pdeljanov/Symphonia/releases/tag/v0.6.0)), and the container. Read `format.metadata()` and take the most recent revision that has a `TrackTitle`.

### lofty

lofty 0.26.0 ([`SUPPORTED_FORMATS.md`](https://github.com/Serial-ATA/lofty-rs/blob/0.26.0/SUPPORTED_FORMATS.md)):

| File | Tags read |
|---|---|
| AIFF | ID3v2, text chunks (`NAME` → `ItemKey::TrackTitle`, from `lofty/src/iff/aiff/tag/mod.rs`) |
| FLAC | Vorbis comments, ID3v2 (read-only) |
| MP3 | ID3v2, ID3v1, APE, Lyrics3 |
| Ogg Vorbis | Vorbis comments |
| WAV | ID3v2 (`ID3 ` or `id3 ` chunk, `lofty/src/iff/wav/read.rs`), RIFF INFO (`INAM`) |

lofty covers every title location for the five formats, including WAV `id3 `. It is the simpler tool for "title, else filename": one `lofty::read_from_path` (with property reading turned off), then `tag.title()`.

**Recommendation:** read titles with lofty. Reading with Symphonia alone is viable if burnarr accepts that WAV files with only an ID3 chunk fall back to the filename.

## 3. Exact durations without a full decode

CD capacity is counted in sectors of 588 stereo frames (2352 bytes, 1/75 s), so an exact frame count is better than milliseconds. Probing with Symphonia (`get_probe().probe(...)`) reads headers only, and fills `Track::num_frames`:

| Format | Where `num_frames` comes from | Exact? |
|---|---|---|
| WAV | `data` chunk length ÷ block align | Yes. If the RIFF length is `u32::MAX` (ffmpeg writing to stdout), the length is unknown (`wave/mod.rs` ~89–91, ~163). |
| AIFF | `COMM` `numSampleFrames` | Yes |
| FLAC | `STREAMINFO` total samples (`flac/demuxer.rs` ~441) | Yes when non-zero. FLAC allows 0 for "unknown", and then `num_frames` is `None`. |
| OGG Vorbis | Granule position of the last page; the reader seeks to the end of the file at open when the source is seekable (`ogg/demuxer.rs` ~395–409, `ogg/logical.rs` ~399–510) | Yes for a seekable file. End padding comes from the last two pages. |
| MP3 with Xing/Info + LAME | Xing frame count × samples per frame − delay − padding | Yes, sample-exact |
| MP3 with Xing/Info, no LAME | Xing frame count × samples per frame | Exact frame count. The decoder's 529-sample delay stays in. |
| MP3 with VBRI only | VBRI frame count × samples per frame | Frame count exact; delay not trimmed |
| MP3 with no header | Average of the first 16 frames, file length ÷ average | **No.** Wrong for VBR without a header, off by a frame for CBR with padding bits, and the file length includes trailing ID3v1/APE tags. Also causes the truncation bug above. |

So a header-reported length is wrong for a **VBR MP3 without a Xing/Info or VBRI header** (and only approximately right for a CBR MP3 without one). Encoders normally write a Xing/Info header (ffmpeg needs `-write_xing 0` to omit it, per #638), but files from some LAME 3.99.5 settings and older tools lack it.

**Cheap exact fallback for MP3:** iterate `format.next_packet()` without decoding and sum each packet's `block_dur()`. This reads the whole file and parses frame headers but runs no DSP. Combine it with the gapless rule above (no LAME tag means no trimming, so the decoded length equals the sum).

**lofty is not good enough for capacity.** Its `Properties::duration()` is a `std::time::Duration` rounded to milliseconds. For MP3 it uses the Xing/VBRI frame count without subtracting encoder delay or padding, and without a header it estimates from the first frame's bitrate; its code has `// TODO: Actually handle VBR streams, this still assumes CBR` ([`lofty/src/mpeg/properties.rs`](https://github.com/Serial-ATA/lofty-rs/blob/0.26.0/lofty/src/mpeg/properties.rs) lines ~150–231).

After resampling, the 44.1 kHz frame count is `n × 44100 ÷ source_rate`. rubato's `process_all` trims its own startup delay so output lines up with input (below). Whether the result is rounded up or down for a non-integer product is not documented; budget one frame either way.

## 4. Conversion to CD audio

The target from IMAPI2 is "44.1KHz, 16-bit stereo, raw audio samples. This is the same format used by the audio samples in a Microsoft WAV audio file (without the header)", that is, interleaved signed 16-bit little-endian ([`AddAudioTrack`](https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2trackatonce-addaudiotrack)).

### Resampling: rubato

- rubato 5.x takes input and output through the `audioadapter` 5.0 traits (`Adapter`/`AdapterMut`); `audioadapter-buffers` provides ready-made adapters. The v0.16-era `Vec<Vec<f32>>` API is gone (`SequentialSliceOfVecs` wraps it) ([README](https://github.com/HEnquist/rubato/blob/v5.1.1/README.md)).
- For a fixed ratio such as 48 → 44.1 kHz, the README recommends the synchronous `Fft` resampler: "both fast and high quality, so it is the natural choice whenever the ratio is fixed". It needs the default `fft_resampler` feature, and `FixedSync::Both` suits offline work.
- `Resampler::process_all()` resamples a whole clip in memory and "trims the startup delay, so the result lines up with the input"; `process_all_into_buffer()` does the same into a caller buffer. The README warns not to call `process()` once with the whole clip, since it does not trim the delay.
- For long sources, whole-clip in-memory processing may be too large (10 minutes at 96 kHz stereo `f32` is about 460 MB). The streaming path is `process_into_buffer` per chunk with `input_frames_next()`/`output_frames_next()`, trimming `output_delay()` frames yourself and flushing the tail. The README documents these methods; it does not give a whole-file streaming recipe, so this needs a test against `process_all`.
- Skip the resampler entirely when the source is already 44.1 kHz.

### Bit depth: TPDF dither, except for exact 16-bit sources

- Symphonia decodes to its own sample types (`i16`/`i24`/`i32`/`f32`/...) and can convert to `f32`. MP3 and Vorbis decode to float; FLAC, WAV and AIFF may be 8, 16, 24 or 32-bit integer or float.
- Reducing to 16 bits: SoX, the usual reference tool, "automatically adds TPDF dither when the output bit-depth is less than 24" and bit depth is reduced. Its stated reason: quantisation distortion is "decorrelated by adding a small amount of white noise", to "mask audible quantization effects" ([sox(1)](https://manpages.debian.org/bookworm/sox/sox.1.en.html), "Dithering" and the `dither` effect). Truncation keeps that distortion correlated with the signal, which is audible on quiet fades.
- There is no maintained audio dither crate on crates.io (a search for "dither" returns only image dithering crates). TPDF is a few lines: add `(r1 - r2)` with `r1`, `r2` uniform in [0, 1) LSB, then round and clamp to `i16`. Any small PRNG works.
- **Do not dither a source that is already 16-bit at 44.1 kHz.** It needs no requantisation; `i16 → f32 → i16` is lossless, and dithering would only add noise. Pass such samples through bit-exact. Dither only when the signal was resampled, decoded from a lossy codec, or came from more than 16 bits.

### Channels

- Mono to stereo: copy the one channel to left and right. This is what "dual mono" means; no level change is needed.
- Stereo: pass through.
- **More than two channels (5.1 FLAC or WAV, for example) is not covered by the standing decision.** It needs a downmix rule or a rejection; see "Surprises".

## 5. Licences

All resolved crates for the set above (`cargo metadata` on 2026-12-15):

- **MPL-2.0:** `symphonia`, `symphonia-core`, `symphonia-common`, `symphonia-metadata`, `symphonia-format-riff`, `symphonia-format-ogg`, `symphonia-bundle-flac`, `symphonia-bundle-mp3`, `symphonia-codec-pcm`, `symphonia-codec-vorbis`.
- **Permissive:** everything else: `lofty`, `lofty_attr`, `ogg_pager`, `rubato`, `audioadapter*`, `rustfft`, `realfft`, `num-*`, `windowfunctions` (MIT), `data-encoding` (MIT), `extended` (MIT), `simd-adler32` (MIT), `zlib-rs` (Zlib), `byteorder` (Unlicense OR MIT), `audio-codec-algorithms` (0BSD OR Apache-2.0), `unicode-ident` ((MIT OR Apache-2.0) AND Unicode-3.0), and others under MIT OR Apache-2.0.
- No GPL or LGPL crates are in the tree.

Burnarr is MIT (`Cargo.toml`, `LICENSE`). MPL-2.0 is a file-level copyleft and is compatible with distributing an MIT app:

- §3.3: "You may create and distribute a Larger Work under terms of Your choice, provided that You also comply with the requirements of this License for the Covered Software."
- §3.2: when distributing the Covered Software in executable form, it "must also be made available in Source Code Form", and "You must inform recipients of the Executable Form how they can obtain a copy". The executable may be sublicensed as long as it does not "limit or alter the recipients' rights in the Source Code Form" ([MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/)).

In practice: using Symphonia unmodified from crates.io, ship a third-party notice that names it, says it is MPL-2.0 and links its source. If burnarr ever patches a Symphonia file (for example to fix #638 locally), that patched file must be published under MPL-2.0. The MIT and Apache-2.0 crates need their copyright and licence text in the same notice. Installers and distribution are out of scope for the MVP, but the notice file will be needed when they come.

MP3 patent status was not checked against a primary source here; Symphonia only says its default set is "royalty-free open standard codecs".

## IMAPI2 input format (context for #9)

Not part of #4's question, but it constrains the decode output:

- `IDiscFormat2TrackAtOnce::AddAudioTrack` (track-at-once): "Due to the nature of track-at-once recording, a two-second gap is added between successive audio tracks." It also pads any track under 4 seconds ([docs](https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2trackatonce-addaudiotrack)).
- `IRawCDImageCreator::AddTrack` (disc-at-once image): `IMAPI_CD_SECTOR_AUDIO` is the only supported type; "The data stream must be at least 4 seconds (300 sectors) long. Data stream may not cause final sector to exceed LBA 398,099 (MSF 88:29:74)" ([docs](https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-irawcdimagecreator-addtrack)).

## Surprises and open questions

- **Gapless needs `IRawCDImageCreator`, not track-at-once** (affects #9). Track-at-once always inserts 2 s gaps.
- **Every track has a 4-second minimum** in both IMAPI2 paths. In gapless mode a track shorter than 4 s would be padded with silence, which breaks gaplessness, so it needs a rule (affects #7, #8, #9).
- **Hard capacity ceiling at LBA 398,099** (88:29:74) for raw images, whatever the disc reports (affects #8).
- **Tracks are not sector-aligned.** A track whose length is not a multiple of 588 frames must be padded (or, for gapless, the remainder carried into the next track) before IMAPI2. The docs above do not say whether `AddTrack` pads a partial final sector; this needs checking for #9.
- **Symphonia #638:** MP3s without a Xing header lose their tail unless burnarr applies the workaround. It should be a named test case.
- **More than two channels** is not covered by "converted to stereo" (affects #7 or the spec: downmix or reject).
- **MP3 and AIFF are opt-in Symphonia features.** A default `symphonia` dependency silently lacks them.
- **Symphonia 0.6 broke the 0.5 API**, so most online examples are stale.
- **MPL-2.0 brings a notice obligation** (affects #10 only if a crate vendors or patches Symphonia).
