# What IMAPI2 can do for burning audio CDs from Rust

Research for issue #3. Researched 2026-12-15 against Microsoft Learn's IMAPI2 reference, the Windows SDK `imapi2.idl`, the `windows` crate 0.62.2 source, and live experiments against `imapi2.dll` on Windows 11 (build 26300). The test machine had no optical drive, so everything that needs a drive and a disc is from documentation only and is marked as such.

## Summary

- **Gapless needs `IDiscFormat2RawCD` (disc-at-once).** Track-at-once always inserts a 2-second gap. But we do not have to build the raw image ourselves: `IRawCDImageCreator` (Windows 7+, in the box) takes one PCM stream per track and produces the full disc-at-once image with lead-in, pregaps, TOC and subcode. The same object does both modes: gapless by default, 2-second gaps with `DisableGaplessAudio = TRUE`.
- **Microsoft Learn has the `DisableGaplessAudio` default backwards.** The SDK IDL and a live test agree that the default (`FALSE`) is gapless. Set it explicitly.
- **Every track has to be whole sectors (a multiple of 2352 bytes) and at least 300 sectors (4 s) long, and there can be at most 99 tracks.** `AddTrack` rejects anything else. For truly gapless output, the pipeline has to move samples across track boundaries so each track ends on a sector boundary, rather than padding each track with silence.
- **Disc-at-once writes only blank CD-R or CD-RW.** A CD-RW holding data has to be erased first, and erasing is out of scope for the MVP.
- **Cancelling a disc-at-once burn ruins a CD-R.** It can keep writing for up to three minutes, and it leaves the disc in an indeterminate state. Cancellation can only be requested from inside the progress event handler.
- **From Rust:** the `windows` crate (feature `Win32_Storage_Imapi`) has every interface and CLSID. There is no existing Rust wrapper or prior art, so we write roughly 300–500 lines of COM glue ourselves, including an `IDispatch`-based event sink and an `IStream` for audio. Do the burn on a dedicated multithreaded-apartment (MTA) thread.

## 1. Disc-at-once (gapless)

### Is `IDiscFormat2RawCD` the only way?

Yes, within IMAPI2. IMAPI2 has two audio writers: `IDiscFormat2TrackAtOnce` and `IDiscFormat2RawCD`. Track-at-once documents a forced 2-second gap (section 2). `IDiscFormat2RawCD` "write[s] raw images to a disc device using Disc At Once (DAO) mode", and its `WriteMedia` docs say "One common usage is to write audio CDs without a 2-second gap between tracks" [RawCD], [WriteMedia]. `IDiscFormat2Data` and `IDiscFormat2Erase` don't write audio.

### What image do we have to build?

**None, if we use `IRawCDImageCreator` (recommended).** It "create[s] a RAW CD image for use in writing to CD media in Disc-at-Once (DAO) mode. Images created with this interface can be written to CD media using the IDiscFormat2RawCD interface" [Creator]. It shipped for XP SP2/Vista in the Windows Feature Pack for Storage and is "supported natively in Windows 7" [Creator], so it is present on every Windows we would target. CLSID `MsftRawCDImageCreator` is `{25983561-9D65-49CE-B335-40630D901227}`. It is registered on Windows 11 as `imapi2.dll`, "Raw CD Image Creator".

Workflow:

1. `CoCreateInstance(MsftRawCDImageCreator)`.
2. Optionally set `ResultingImageType`, `DisableGaplessAudio`, `MediaCatalogNumber` and `StartingTrackNumber` before adding tracks. Microsoft recommends setting `DisableGaplessAudio` "only ... before the process of adding tracks to the image has begun" [DisableGapless].
3. Call `AddTrack(IMAPI_CD_SECTOR_AUDIO /* = 0 */, IStream*)` once per track. It returns the track number (1–99). "IMAPI_CD_SECTOR_AUDIO is the only value supported" [AddTrack]. The stream is raw 44.1 kHz/16-bit/stereo PCM with no WAV header, the same format `AddAudioTrack` documents [AddAudioTrack].
4. Optionally set per-track properties through `get_TrackInfo(n)`, which returns an `IRawCDImageTrackInfo`. The properties are ISRC, pre-emphasis, the digital copy bit, and extra indexes (`AddTrackIndex` and `ClearTrackIndex`) [TrackInfo].
5. Call `CreateResultImage()`, which returns an `IStream`. "can only be called once, and will result in the object becoming read-only ... The resulting IStream object will be a disc image which starts at MSF 95:00:00, to allow writing of a single image to media with multiple starting addresses" [CreateResult].
6. Give that stream to `IDiscFormat2RawCD::WriteMedia`, which writes from MSF 95:00:00. If needed, it seeks forward to the disc's actual lead-in start, "If the IStream::Seek method fails, the method will call the IStream::Read method repeatedly" [WriteMedia].

The image creator generates the lead-in (TOC in subcode), the track-1 pregap, inter-track pregaps and lead-out. We supply only PCM. The docs don't say whether `CreateResultImage` reads all track streams up front or lazily. `AddTrack` "saves the interface pointer as the next track" [AddTrack], which suggests it reads at write time, so the track streams must stay valid and readable until `WriteMedia` returns.

### Constraints `AddTrack` enforces

From the docs [AddTrack], confirmed by experiment unless noted:

- **At least 4 seconds (300 sectors) per track.** A 100-sector stream failed with `E_INVALIDARG` ("Value does not fall within the expected range").
- **A whole number of sectors.** A stream of `750 × 2352 + 4` bytes failed with `E_INVALIDARG`. The docs don't state this rule; it was observed.
- **The program must end by LBA 398,099 (MSF 88:29:74)**, because "leadout would then exceed the MSF 89:59:74 maximum" [AddTrack]. That is the creator's hard ceiling, about 88½ minutes. The real limit is the disc's `LastPossibleStartOfLeadout` (section 3).
- **99 tracks** (the track index range is 1–99 [Creator]).
- **`StartingTrackNumber = 5` made the next `AddTrack` fail** with `E_INVALIDARG`. Observed only; the docs say nothing. Keep the default of 1.

### Gapless vs 2-second gaps: the `DisableGaplessAudio` contradiction

Microsoft Learn contradicts itself and the SDK:

- The [DisableGapless] summary says the property "defaults to a value of VARIANT_FALSE, which disables the use of 'gapless' recording", and its parameter text says "VARIANT_FALSE disables 'Gapless Audio', while VARIANT_TRUE enables it". That inverts the property's name.
- The SDK's `imapi2.idl` (10.0.16299) helpstring says: `"Disables gapless recording of consecutive audio tracks."`, which means TRUE disables.
- **Live test.** Three 750-sector tracks on Windows 11 26300 (`IRawCDImageTrackInfo::StartingLba`):

| `DisableGaplessAudio` | Track 1 | Track 2 | Track 3 | `StartOfLeadout` |
| --- | --- | --- | --- | --- |
| default (reads back `FALSE`) | 0 | 750 | 1500 | 2250 |
| `FALSE` | 0 | 750 | 1500 | 2250 |
| `TRUE` | 0 | 900 | 1800 | 2550 |

**Conclusion: `FALSE` (the default) is gapless; `TRUE` inserts a 150-sector (2 s) silent gap before every track after the first.** Burnarr should set the property explicitly for both modes and keep a unit test (Windows-only, no drive needed) that checks the `StartingLba` layout, so a future Windows change is caught.

The docs describe gapless mode as follows: "the last 2 seconds of audio data from the previous audio track are encoded in the pregap area of the next audio track" [DisableGapless]. In other words, the final 150 sectors of track N carry track N+1's index-0 subcode, so a player counts them down as "-00:02" of the next track. No audio is lost and track starts (index 1) stay contiguous, as the table shows. This is the usual Red Book layout for gapless discs. The Red Book (IEC 60908) is paywalled and was not consulted directly.

The 2-second mode is global. The API has no per-track pregap length, only the on/off switch. Custom gaps per track would mean appending silence to the PCM of the previous track in gapless mode.

### Sector modes (`ResultingImageType` / `RequestedSectorType`)

`IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE` [SectorType]:

| Value | Name | Meaning | Measured image bytes per sector |
| --- | --- | --- | --- |
| 1 | `SUBCODE_PQ_ONLY` | P and Q subchannel | 2368 (2352 + 16) |
| 2 | `SUBCODE_IS_COOKED` | de-interleaved R–W (P–W) | 2448 (2352 + 96) |
| 3 | `SUBCODE_IS_RAW` | raw interleaved P–W | 2448 (2352 + 96) |

- The creator's default `ResultingImageType` read back as 2 (cooked). `IDiscFormat2RawCD::RequestedSectorType` also defaults to cooked [RequestedSectorType], so the defaults match. Microsoft calls this format "DAO-96" [WriteMedia].
- `put_RequestedSectorType` fails unless the media is prepared (`E_IMAPI_DF2RAW_MEDIA_IS_NOT_PREPARED`) [RequestedSectorType]. Set it after `PrepareMedia`, choosing from `get_SupportedSectorTypes`.
- The docs never state that the image type and the writer's sector type must match. It follows from the byte layout. Set both to the same value, and fall back to `PQ_ONLY` (1) if the drive doesn't list `COOKED` (2). PQ-only is enough for plain audio, since R–W carries only CD-Text and CD+G, both out of scope. The MMC-5 "Write Parameters" mode page data-block types behind these values are in the T10 MMC drafts. Microsoft links them (ftp.t10.org/t10/drafts/mmc5), but they are not publicly downloadable now and were not consulted.

### Image size (feeds the burn pipeline)

Measured: 3 × 750 sectors of audio produced 31,650 image sectors. That is 22,500 sectors from MSF 95:00:00 up to LBA 0 (lead-in area plus the 150-sector track-1 pregap), then 2,250 of program, then 6,900 of lead-out. For a full 80-minute disc (360,000 sectors) in cooked mode, that is about (22,500 + 360,000 + 6,900) × 2448 B ≈ **953 MB**. The image stream is generated from our track streams, so it doesn't have to exist as a file. If we stage the decoded PCM on disk, though, budget about 847 MB of temporary space for 80 minutes of audio (360,000 × 2352 B).

## 2. Track-at-once (`IDiscFormat2TrackAtOnce`)

From [TAO] and [AddAudioTrack]:

- **Gaps:** "Due to the nature of track-at-once recording, a two-second gap is added between successive audio tracks. This gap is normally hidden by PC-based players, but may be noticeable on some consumer electronics equipment." This can't be turned off, so **TAO cannot do gapless.**
- **Minimum length:** "The minimum track size is 4 seconds and if needed, the track data will be enlarged to meet this requirement" (padded with silence, not rejected).
- **99 tracks max** (`E_IMAPI_DF2TAO_TRACK_LIMIT_REACHED`).
- **Media:** "write audio to blank CD-R or CD-RW media". `DoNotFinalizeMedia` keeps the disc open so a later session can add tracks, and `NumberOfExistingTracks`, `FreeSectorsOnMedia` and `ExpectedTableOfContents` exist for that.
- **Stream:** raw PCM per track. Each `AddAudioTrack` is a synchronous write of one track.
- **Cancelling** (`CancelAddTrack`) is gentler than DAO: "will attempt to keep the media in a usable state and will simply treat the canceled track as being shorter" [CancelAddTrack].
- No CD-Text, ISRC or MCN control.

Since gapless is required and DAO can also produce 2-second gaps, **TAO adds nothing burnarr needs.** Using DAO for both modes keeps one code path. TAO is worth keeping in mind only as a fallback for a drive that doesn't support raw DAO writing (`IDiscFormat2RawCD::IsRecorderSupported` returns false). The docs don't say how common such drives are.

## 3. Drives and disc state

**Enumerating drives** [DiscMaster], [Recorder]:

- `MsftDiscMaster2` (`IDiscMaster2`): `Count`, `Item(i)` / `_NewEnum` yield unique-ID strings. `IsSupportedEnvironment` is false when there are no optical drives or no permission (the test machine returned `False`, `Count = 0`).
- For each ID, create a `MsftDiscRecorder2` and call `InitializeDiscRecorder(id)`. You can then read `VendorId`, `ProductId`, `ProductRevision` and `VolumePathNames` (drive letters, for display), along with `SupportedProfiles` and `CurrentProfiles` (MMC profile numbers), `EjectMedia`/`CloseTray`, and `AcquireExclusiveAccess`.
- `DDiscMaster2Events` fires `NotifyDeviceAdded` / `NotifyDeviceRemoved` (DISPIDs 0x100/0x101) for drive hot-plug. **IMAPI2 has no media-inserted or media-removed event.** The docs list only these two, so detecting a disc change needs polling or a Win32 `WM_DEVICECHANGE` listener (not researched here).
- Per drive, `IDiscFormat2RawCD::IsRecorderSupported(recorder)` says whether the drive can do raw DAO, and `IsCurrentMediaSupported(recorder)` says whether the current disc is usable [Format2].

**Reading disc state.** Each case maps to these calls:

| State | How to tell |
| --- | --- |
| No disc | `CurrentPhysicalMediaType` returns `IMAPI_MEDIA_TYPE_UNKNOWN` (0), "unknown media type or the recorder is empty" [MediaType]. Calls that touch media fail with `E_IMAPI_RECORDER_MEDIA_NO_MEDIA` (0xC0AA0202). `E_IMAPI_RECORDER_MEDIA_BECOMING_READY` (0xC0AA0205) means retry soon. |
| Disc type | `CurrentPhysicalMediaType`: `CDR` = 2, `CDRW` = 3, `CDROM` = 1 (pressed or unwritable), DVD and BD values for others [MediaType]. |
| Blank CD-R / CD-RW | `IDiscFormat2::MediaPhysicallyBlank` is true. That is "reported as physically blank by the drive", the positive check. `MediaHeuristicallyBlank` is for DVD+RW/DVD-RAM [Heuristic]. |
| CD-RW with data, finalised disc, full or appendable disc | `MediaPhysicallyBlank` is false, and DAO refuses it: `PrepareMedia`/`WriteMedia` return `E_IMAPI_DF2RAW_MEDIA_IS_NOT_BLANK` (0xC0AA0607), "Only blank CD-R/RW media is supported" [PrepareMedia]. For a finer reason, an `IDiscFormat2Data` with the same recorder exposes `CurrentMediaStatus`, a bitmask including `BLANK` 0x2, `APPENDABLE` 0x4, `FINAL_SESSION` 0x8, `ERASE_REQUIRED` 0x800, `NON_EMPTY_SESSION` 0x1000, `WRITE_PROTECTED` 0x2000, `FINALIZED` 0x4000, and `UNSUPPORTED_MEDIA` 0x8000 [MediaState]. That property belongs to the data writer, and the docs don't say how it classifies an audio-only disc. |
| Upside down, write-protected, speed mismatch | Dedicated HRESULTs on most calls: `..._MEDIA_UPSIDE_DOWN` 0xC0AA0204, `..._WRITE_PROTECTED` 0xC0AA0209, `..._SPEED_MISMATCH` 0xC0AA020F [PrepareMedia]. |

**Capacity:**

- `IDiscFormat2RawCD::LastPossibleStartOfLeadout` gives the last LBA where the lead-out may start, which is the disc's real audio capacity in sectors (÷ 75 = seconds). It **requires `PrepareMedia`** (`E_IMAPI_DF2RAW_MEDIA_IS_NOT_PREPARED`) [LastLeadout]. `PrepareMedia` takes an exclusive lock and fails on non-blank media, so this reading is only available at burn time.
- Compare it with the image creator's `StartOfLeadout`. The docs say the method "can be utilized to determine if the image can be written to a piece of media by comparing it against the LastPossibleStartOfLeadout" [Creator]. `StartOfLeadoutLimit` (default read back as 443,099) can also be set to make the creator reject an over-long image.
- `IDiscFormat2TrackAtOnce::TotalSectorsOnMedia` ("total sectors available on the media if writing one continuous audio track") also requires `PrepareMedia` on that writer [TAOTotal]. `IDiscFormat2Data::TotalSectorsOnMedia` doesn't document a prepare requirement, but "does not necessarily reflect the total usable sectors on the media, not even for a blank disc" [DataTotal].
- **So no documented, lock-free call returns a blank disc's exact capacity before the burn.** The realistic design is to show capacity against a nominal 80:00 (or 74:00) while editing, then check exactly after `PrepareMedia` and before `WriteMedia`, failing cleanly if the project doesn't fit.

## 4. Write speeds

From [SetWriteSpeed] and [SpeedDescriptors]:

- **Listing:** `get_SupportedWriteSpeeds` returns a SAFEARRAY of VARIANT speeds in sectors per second, for "the disc recorder and current media". `get_SupportedWriteSpeedDescriptors` returns `IWriteSpeedDescriptor` objects (media type, speed, pure-CAV flag). Both need a recorder (`E_IMAPI_DF2RAW_NO_RECORDER_SPECIFIED`) and a disc in the drive.
- **Units:** the SDK defines `IMAPI_SECTORS_PER_SECOND_AT_1X_CD = 75`, so "16×" is 1200 (imapi2.idl).
- **Setting:** `SetWriteSpeed(RequestedSectorsPerSecond, RotationTypeIsPureCAV)`. `-1` (0xFFFFFFFF) means fastest, and that is the default. If the drive doesn't support the requested speed it uses the closest one and returns the success code `S_IMAPI_SPEEDADJUSTED` (0x00AA0004), or `S_IMAPI_ROTATIONADJUSTED`/`S_IMAPI_BOTHADJUSTED`. Read `CurrentWriteSpeed` back to see what you got. In Rust these are success HRESULTs, so `windows::core::Result` treats them as `Ok`. Read `CurrentWriteSpeed` instead of relying on the code.
- `BufferUnderrunFreeDisabled` exists on both writers. The default leaves buffer-underrun protection enabled, and `E_IMAPI_LOSS_OF_STREAMING` (0xC0AA0300) is the underrun failure.

## 5. Progress, phases and cancelling

**Events.** `MsftDiscFormat2RawCD` is a connection-point source: the IDL coclass lists `IConnectionPointContainer` and `[default,source] interface DDiscFormat2RawCDEvents`. Get `IConnectionPointContainer`, call `FindConnectionPoint(&DDiscFormat2RawCDEvents::IID)`, then `Advise(sink)`. Its single method, `Update(IDispatch* object, IDispatch* progress)` (DISPID 0x200), fires during `WriteMedia`/`WriteMedia2`, and return values are ignored [Update]. Query `progress` for `IDiscFormat2RawCDEventArgs`:

- `CurrentAction`, an `IMAPI_FORMAT2_RAW_CD_WRITE_ACTION` [WriteAction]: `UNKNOWN` 0, `PREPARING` 1 ("Preparing to write the session"), `WRITING` 2 ("Writing session data"), `FINISHING` 3 ("Synchronizing the drive's cache with the end of the data written to disc"). There is no separate lead-in/lead-out phase, and no "completed" or "verifying" phase for raw writes. `WriteMedia` returning is the completion signal.
- `ElapsedTime` and `RemainingTime` (seconds).
- Inherited from `IWriteEngine2EventArgs`: `StartLba`, `SectorCount`, `LastReadLba`, `LastWrittenLba`, plus `TotalSystemBuffer`/`UsedSystemBuffer`/`FreeSystemBuffer` [WE2Args]. Percent done is `(LastWrittenLba - StartLba) / SectorCount`, as in Microsoft's own sample [Monitoring]. For DAO, LBAs start in the lead-in region, which is negative, so treat them as signed `i32`. The docs don't say whether the lead-in counts toward `SectorCount`; check on hardware.

TAO has the equivalent `DDiscFormat2TrackAtOnceEvents` with `IMAPI_FORMAT2_TAO_WRITE_ACTION`: preparing, writing, finishing ("Closing the track or closing the session"), verifying [TAOAction]. TAO also reports `CurrentTrackNumber`.

**Cancelling.** `IDiscFormat2RawCD::CancelWrite` [Cancel]:

- "you must call this method from the DDiscFormat2RawCDEvents::Update event handler". In practice, the UI sets a flag and the next `Update` calls `CancelWrite`.
- "You must also call ... ReleaseMedia after calling this method."
- "when writing to a CD, the write operation can continue for up to three more minutes."
- "This method leaves the media in an indeterminate state. For rewriteable media, you should call ... EraseMedia". A cancelled DAO burn therefore wastes a CD-R and leaves a CD-RW needing an erase, which is out of MVP scope. `WriteMedia` then returns `E_IMAPI_REQUEST_CANCELLED` (0xC0AA0002) [WriteMedia].

**Logoff and suspend** [Logoff]: during a burn, return FALSE to `WM_QUERYENDSESSION`, and call `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` to prevent idle suspend. Microsoft notes this "will only prevent system idle, not an in-progress Suspend". On Vista and later, suspend can't be vetoed (`PBT_APMQUERYSUSPEND` is no longer delivered).

## 6. Calling it from Rust

**Bindings.** The `windows` crate (0.62.2 is in our lockfile) generates everything under `windows::Win32::Storage::Imapi` behind the Cargo feature `Win32_Storage_Imapi`, plus `Win32_System_Com`, `Win32_System_Ole` and `Win32_System_Variant` for the dispatch, SAFEARRAY and VARIANT types. It includes `IDiscMaster2`, `IDiscRecorder2`, `IDiscFormat2RawCD`, `IRawCDImageCreator`, `IRawCDImageTrackInfo`, `IDiscFormat2TrackAtOnce`, the event interfaces, and the CLSIDs (`MsftDiscMaster2`, `MsftDiscRecorder2`, `MsftDiscFormat2RawCD`, `MsftRawCDImageCreator`, `MsftDiscFormat2TrackAtOnce`) [windows-rs]. Every method is `unsafe` and uses `BSTR`, `VARIANT_BOOL` and `SAFEARRAY`, so a thin safe wrapper is warranted. That wrapper is the natural real implementation of the drive trait.

**Threading.** Registry `InprocServer32\ThreadingModel` on Windows 11 26300 (local check):

| Class | ThreadingModel |
| --- | --- |
| `MsftDiscFormat2RawCD`, `MsftRawCDImageCreator`, `MsftDiscRecorder2`, `MsftDiscFormat2TrackAtOnce` | `Free` |
| `MsftDiscMaster2` | `Both` |

`Free` objects live in the MTA. Created from a single-threaded-apartment (STA) thread, such as a UI thread that called `OleInitialize`, you get cross-apartment proxies, and callbacks are marshalled back through that thread's message loop. **Recommendation:** run all IMAPI work on a dedicated burn thread that calls `CoInitializeEx(None, COINIT_MULTITHREADED)`. `WriteMedia` "is synchronous" [WriteMedia] and blocks that thread for the whole burn. `Update` will then be called on an IMAPI-owned MTA thread, so the sink must be `Send + Sync`. It forwards progress over a channel to the GPUI side and checks an `AtomicBool` to decide whether to call `CancelWrite`. Drive enumeration and disc-state polling can share that thread or use another MTA thread, which keeps COM entirely off GPUI's thread.

**Event sink.** `DDiscFormat2RawCDEvents` derives from `IDispatch`, and the `windows` crate generates `DDiscFormat2RawCDEvents_Impl: IDispatch_Impl` with `fn Update(&self, object: Ref<IDispatch>, progress: Ref<IDispatch>)`. So `#[implement(DDiscFormat2RawCDEvents)]` also requires implementing the four `IDispatch` methods. **The docs don't say whether IMAPI fires the event through the vtable `Update` or through `IDispatch::Invoke` with DISPID 0x200**, and Microsoft's only sample is VBScript, which always uses `Invoke` [Monitoring]. Implement both: `Invoke` should dispatch DISPID `DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE` (512) to the same code, and `GetIDsOfNames`/`GetTypeInfo` can return `E_NOTIMPL`. Check on hardware which path fires.

**Audio streams.** `AddTrack` needs an `IStream`. There are two options:

1. Decode each track to a temporary raw-PCM file, already sector-aligned, and open it with `SHCreateStreamOnFileEx` (shlwapi). This is simple and was proven in the experiment above. It costs about 847 MB of temporary disk for 80 minutes, and the files must outlive `WriteMedia`.
2. Implement `IStream` in Rust over in-memory or streamed decoded audio (`#[implement(IStream)]`: `Read`, `Seek`, `Stat` at least). It must support `Stat` for the size and probably `Seek`; the docs don't say which methods the creator calls. A whole disc in memory is about 847 MB, too large to hold comfortably.

Option 1 also makes decode errors surface before the burn starts, which suits DAO: an underrun or read failure mid-disc ruins the disc. Decoding everything first is the safer pipeline.

**Prior art.** No crate on crates.io wraps IMAPI2. A search for "imapi" found nothing relevant, and a GitHub code search for `IRawCDImageCreator` / `IDiscFormat2RawCD` in Rust found only vendored copies of `windows-sys` bindings. The nearest prior art is Microsoft's Windows SDK 7.1 C# interop sample `winbase/imapi/interop/imapiv2raw.cs` (mirrored on GitHub) and the VBScript samples on Learn.

**A minimal burn sequence** (from the per-method remarks):

```text
burn thread: CoInitializeEx(MTA)
recorder = MsftDiscRecorder2; recorder.InitializeDiscRecorder(id)
creator  = MsftRawCDImageCreator
creator.DisableGaplessAudio = (mode == TwoSecondGaps)   // set explicitly; FALSE = gapless
for track: creator.AddTrack(IMAPI_CD_SECTOR_AUDIO, pcm_stream)   // ≥300 sectors, whole sectors
image    = creator.CreateResultImage()
writer   = MsftDiscFormat2RawCD
writer.Recorder = recorder; writer.ClientName = "burnarr"         // ClientName required before PrepareMedia
writer.PrepareMedia()                                             // exclusive lock; fails if not blank
check creator.StartOfLeadout <= writer.LastPossibleStartOfLeadout
writer.RequestedSectorType = creator.ResultingImageType           // ensure supported
writer.SetWriteSpeed(speed or -1, FALSE)
Advise(DDiscFormat2RawCDEvents sink)
writer.WriteMedia(image)                                          // blocks; Update events; cancel only from Update
writer.ReleaseMedia()                                             // always, including after cancel or error
```

## Open questions for hardware testing

- Whether `Update` arrives through the vtable or `IDispatch::Invoke`.
- Whether `SectorCount`/`LastWrittenLba` include the lead-in, for a correct progress bar.
- What `IsRecorderSupported` on `IDiscFormat2RawCD` returns across real drives, and whether any common drive lacks raw DAO (if so, TAO with gaps is the fallback).
- How `IDiscFormat2Data::CurrentMediaStatus` reports a finalised audio CD versus an appendable one.
- Whether a cancelled DAO burn leaves a CD-R readable at all. Assume not.

## Sources

- [RawCD] IDiscFormat2RawCD: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-idiscformat2rawcd
- [WriteMedia] IDiscFormat2RawCD::WriteMedia: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-writemedia
- [PrepareMedia] IDiscFormat2RawCD::PrepareMedia: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-preparemedia
- [RequestedSectorType] IDiscFormat2RawCD::put_RequestedSectorType: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-put_requestedsectortype
- [LastLeadout] IDiscFormat2RawCD::get_LastPossibleStartOfLeadout: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-get_lastpossiblestartofleadout
- [Cancel] IDiscFormat2RawCD::CancelWrite: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-cancelwrite
- [SetWriteSpeed] IDiscFormat2RawCD::SetWriteSpeed: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-setwritespeed
- [SpeedDescriptors] IDiscFormat2RawCD::get_SupportedWriteSpeedDescriptors: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2rawcd-get_supportedwritespeeddescriptors
- [SectorType] IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/ne-imapi2-imapi_format2_raw_cd_data_sector_type
- [WriteAction] IMAPI_FORMAT2_RAW_CD_WRITE_ACTION: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/ne-imapi2-imapi_format2_raw_cd_write_action
- [Update] DDiscFormat2RawCDEvents::Update: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-ddiscformat2rawcdevents-update
- [WE2Args] IWriteEngine2EventArgs: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-iwriteengine2eventargs
- [Creator] IRawCDImageCreator: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-irawcdimagecreator
- [AddTrack] IRawCDImageCreator::AddTrack: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-irawcdimagecreator-addtrack
- [CreateResult] IRawCDImageCreator::CreateResultImage: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-irawcdimagecreator-createresultimage
- [DisableGapless] IRawCDImageCreator::put_DisableGaplessAudio: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-irawcdimagecreator-put_disablegaplessaudio
- [TrackInfo] IRawCDImageTrackInfo: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-irawcdimagetrackinfo
- [TAO] IDiscFormat2TrackAtOnce: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-idiscformat2trackatonce
- [AddAudioTrack] IDiscFormat2TrackAtOnce::AddAudioTrack: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2trackatonce-addaudiotrack
- [CancelAddTrack] IDiscFormat2TrackAtOnce::CancelAddTrack: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2trackatonce-canceladdtrack
- [TAOTotal] IDiscFormat2TrackAtOnce::get_TotalSectorsOnMedia: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2trackatonce-get_totalsectorsonmedia
- [TAOAction] IMAPI_FORMAT2_TAO_WRITE_ACTION: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/ne-imapi2-imapi_format2_tao_write_action
- [Format2] IDiscFormat2: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-idiscformat2
- [Heuristic] IDiscFormat2::get_MediaHeuristicallyBlank: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2-get_mediaheuristicallyblank
- [MediaType] IMAPI_MEDIA_PHYSICAL_TYPE: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/ne-imapi2-imapi_media_physical_type
- [MediaState] IMAPI_FORMAT2_DATA_MEDIA_STATE: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/ne-imapi2-imapi_format2_data_media_state
- [DataTotal] IDiscFormat2Data::get_TotalSectorsOnMedia: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nf-imapi2-idiscformat2data-get_totalsectorsonmedia
- [DiscMaster] IDiscMaster2: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-idiscmaster2
- [Recorder] IDiscRecorder2: https://learn.microsoft.com/en-us/windows/win32/api/imapi2/nn-imapi2-idiscrecorder2
- [Monitoring] Monitoring Progress With Events: https://learn.microsoft.com/en-us/windows/win32/imapi/monitoring-progress-with-events
- [Logoff] Preventing Logoff or Suspend During a Burn: https://learn.microsoft.com/en-us/windows/win32/imapi/preventing-logoff-or-suspend-during-a-burn
- imapi2.idl, Windows SDK 10.0.16299 (mirror): https://github.com/tpn/winsdk-10/blob/master/Include/10.0.16299.0/um/imapi2.idl
- [windows-rs] `windows` crate 0.62.2, `src/Windows/Win32/Storage/Imapi/mod.rs`; docs: https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Storage/Imapi/index.html
- Windows SDK 7.1 IMAPI interop sample (mirror): https://github.com/pauldotknopf/WindowsSDK7-Samples/blob/master/winbase/imapi/interop/imapiv2raw.cs
- Experiments: PowerShell 7 against `imapi2.dll` on Windows 11 Pro 10.0.26300 (no optical drive). They covered `IRawCDImageCreator` track layout with `DisableGaplessAudio` set and unset, track-length and alignment rejection, image size per sector type, default property values, and the registry `ThreadingModel` of each CLSID.
