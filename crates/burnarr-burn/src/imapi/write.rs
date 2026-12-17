//! Writing a disc through IMAPI2's raw disc-at-once writer, the way the
//! probe (#13) burned its gapless test disc: `IRawCDImageCreator` builds the
//! image from one stream per cached track, `IDiscFormat2RawCD::WriteMedia`
//! writes it, and progress arrives through the sink's `IDispatch::Invoke`.
//!
//! Everything here runs on the write's own COM thread (see
//! `ImapiDrive::write`); progress goes back to the burn thread over a
//! channel, because `WriteMedia` blocks this thread until the drive is done.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use burnarr_project::{DiscLayout, GapMode, SAMPLES_PER_SECTOR};
use windows::Win32::Foundation::{
    E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED, VARIANT_FALSE, VARIANT_TRUE,
};
use windows::Win32::Storage::Imapi::{
    DDiscFormat2RawCDEvents, DDiscFormat2RawCDEvents_Impl, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE,
    IDiscFormat2RawCD, IDiscFormat2RawCDEventArgs, IDiscRecorder2, IMAPI_CD_SECTOR_AUDIO,
    IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE, IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED,
    IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY, IRawCDImageCreator, MsftRawCDImageCreator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IConnectionPointContainer,
    IDispatch, IDispatch_Impl, IStream, ITypeInfo,
};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH, VariantToInt32};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows::core::{AsImpl, BSTR, GUID, HSTRING, Interface, PCWSTR, Ref, implement};

use super::status::{Writing, write_failure};
use super::{CLIENT_NAME, hresult, owner, raw_writer, recorder, variants};
use crate::RawProgress;
use crate::drive::{Cancel, DiscState, DriveError, WriteFailure};
use crate::setup::WriteSpeed;

/// Bytes in a sector of CD audio.
const SECTOR_BYTES: u64 = SAMPLES_PER_SECTOR * 4;

/// The 2-second pregap before track 1, which `holds` and `needs` count.
const PREGAP: u64 = 150;

/// `STGM_READ | STGM_SHARE_DENY_WRITE`: the cache's files are only read.
const STREAM_MODE: u32 = 0x20;
/// `FILE_ATTRIBUTE_NORMAL`.
const STREAM_ATTRIBUTES: u32 = 0x80;

/// The disc image IMAPI2 writes: every track of the layout, in order, each
/// from its own cached file.
pub(super) struct Image {
    creator: IRawCDImageCreator,
    tracks: Vec<i32>,
}

impl Image {
    /// Builds the image of `layout` from `files` (one per track, each exactly
    /// the track's sectors), its gaps set by the layout's gap mode.
    /// `DisableGaplessAudio` is set every time: FALSE is gapless, whatever
    /// Microsoft Learn says (ADR 0002).
    pub fn build(
        layout: &DiscLayout,
        files: &[PathBuf],
        sector_type: IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE,
    ) -> windows::core::Result<Self> {
        if files.len() != layout.tracks().len() {
            return Err(E_INVALIDARG.into());
        }
        for (file, track) in files.iter().zip(layout.tracks()) {
            let bytes = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
            if bytes != track.sectors() * SECTOR_BYTES {
                return Err(E_INVALIDARG.into());
            }
        }
        unsafe {
            let creator: IRawCDImageCreator =
                CoCreateInstance(&MsftRawCDImageCreator, None, CLSCTX_ALL)?;
            creator.SetResultingImageType(sector_type)?;
            creator.SetDisableGaplessAudio(match layout.gap_mode() {
                GapMode::Gapless => VARIANT_FALSE,
                GapMode::TwoSeconds => VARIANT_TRUE,
            })?;
            let mut tracks = Vec::with_capacity(files.len());
            for file in files {
                let stream = SHCreateStreamOnFileEx(
                    &HSTRING::from(file.as_os_str()),
                    STREAM_MODE,
                    STREAM_ATTRIBUTES,
                    false,
                    None,
                )?;
                tracks.push(creator.AddTrack(IMAPI_CD_SECTOR_AUDIO, &stream)?);
            }
            Ok(Self { creator, tracks })
        }
    }

    /// Where IMAPI2 put each track's first sector.
    pub fn track_starts(&self) -> windows::core::Result<Vec<i64>> {
        self.tracks
            .iter()
            .map(|&ix| unsafe { Ok(self.creator.get_TrackInfo(ix)?.StartingLba()? as i64) })
            .collect()
    }

    /// The LBA the lead-out starts at.
    pub fn start_of_leadout(&self) -> windows::core::Result<i64> {
        unsafe { self.creator.StartOfLeadout().map(i64::from) }
    }

    /// The finished image, for `WriteMedia`.
    fn stream(&self) -> windows::core::Result<IStream> {
        unsafe { self.creator.CreateResultImage() }
    }
}

/// Hears the writer's progress events. On real hardware they arrive only
/// through `IDispatch::Invoke` (DISPID 512) on the thread running
/// `WriteMedia`, about every half second (#13). Each goes to the burn thread;
/// once burnarr has been asked to cancel, the next event calls `CancelWrite`,
/// the only place IMAPI2 accepts it.
#[implement(DDiscFormat2RawCDEvents)]
pub(super) struct Sink {
    progress: Sender<RawProgress>,
    cancel: Cancel,
    /// The writer, for `CancelWrite` should the event not name it.
    writer: Option<IDiscFormat2RawCD>,
    cancelled: AtomicBool,
}

impl Sink {
    pub fn new(
        progress: Sender<RawProgress>,
        cancel: Cancel,
        writer: Option<IDiscFormat2RawCD>,
    ) -> Self {
        Self {
            progress,
            cancel,
            writer,
            cancelled: AtomicBool::new(false),
        }
    }

    /// Whether this sink has called `CancelWrite`.
    pub fn has_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Sink_Impl {
    /// One progress event: `object` is the writer, `progress` its
    /// `IDiscFormat2RawCDEventArgs`.
    fn update(&self, object: Option<&IDispatch>, progress: Option<&IDispatch>) {
        if let Some(raw) = progress.and_then(read_progress) {
            // The burn thread outlives the write; a closed channel means
            // nobody is listening any more, which changes nothing here.
            let _ = self.progress.send(raw);
        }
        if self.cancel.is_set() && !self.cancelled.swap(true, Ordering::SeqCst) {
            let writer = object
                .and_then(|o| o.cast::<IDiscFormat2RawCD>().ok())
                .or_else(|| self.writer.clone());
            if let Some(writer) = writer {
                // Should it fail, the write runs on to its end; burnarr
                // still reports what WriteMedia returns.
                let _ = unsafe { writer.CancelWrite() };
            }
        }
    }
}

/// The LBAs out of an `IDiscFormat2RawCDEventArgs`.
fn read_progress(progress: &IDispatch) -> Option<RawProgress> {
    let args: IDiscFormat2RawCDEventArgs = progress.cast().ok()?;
    unsafe {
        Some(RawProgress {
            start_lba: args.StartLba().ok()?.into(),
            sector_count: u64::try_from(args.SectorCount().ok()?).ok()?,
            last_written_lba: args.LastWrittenLba().ok()?.into(),
        })
    }
}

impl DDiscFormat2RawCDEvents_Impl for Sink_Impl {
    /// Never called on the probed drive, but handled the same way.
    fn Update(
        &self,
        object: Ref<IDispatch>,
        progress: Ref<IDispatch>,
    ) -> windows::core::Result<()> {
        self.update(object.as_ref(), progress.as_ref());
        Ok(())
    }
}

impl IDispatch_Impl for Sink_Impl {
    fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> windows::core::Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        _: *mut i32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    /// `Update(object, progress)` as an automation call: the arguments
    /// arrive last first, so `rgvarg[0]` is `progress` and `rgvarg[1]` the
    /// writer.
    fn Invoke(
        &self,
        dispid: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        params: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> windows::core::Result<()> {
        if dispid as u32 != DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE || params.is_null() {
            return Ok(());
        }
        // SAFETY: IMAPI2 passes `cArgs` initialised VARIANTs at `rgvarg`.
        unsafe {
            let params = &*params;
            if params.cArgs < 2 || params.rgvarg.is_null() {
                return Ok(());
            }
            let args = std::slice::from_raw_parts(params.rgvarg, params.cArgs as usize);
            let progress = dispatch(&args[0]);
            let object = dispatch(&args[1]);
            self.update(object.as_ref(), progress.as_ref());
        }
        Ok(())
    }
}

/// The IDispatch in a VARIANT, if it holds one.
///
/// # Safety
/// `v` must be an initialised VARIANT.
unsafe fn dispatch(v: &VARIANT) -> Option<IDispatch> {
    unsafe {
        if v.Anonymous.Anonymous.vt == VT_DISPATCH {
            (*v.Anonymous.Anonymous.Anonymous.pdispVal).clone()
        } else {
            None
        }
    }
}

/// The whole write, on the write's COM thread: prepare the disc, build the
/// image, check it fits, write it, and always release the disc.
pub(super) fn write_disc(
    id: &str,
    layout: &DiscLayout,
    files: &[PathBuf],
    speed: WriteSpeed,
    progress: Sender<RawProgress>,
    cancel: Cancel,
) -> Result<(), WriteFailure> {
    let recorder =
        recorder(id).map_err(|e| write_failure(hresult(&e), None, Writing::NotStarted))?;
    let before =
        |e: windows::core::Error| write_failure(hresult(&e), owner(&recorder), Writing::NotStarted);
    let writer = raw_writer(&recorder).map_err(before)?;
    unsafe {
        writer
            .SetClientName(&BSTR::from(CLIENT_NAME))
            .map_err(before)?;
        writer.PrepareMedia().map_err(before)?;
    }
    let result = write_prepared(&recorder, &writer, layout, files, speed, progress, cancel);
    // The drive is burnarr's until this, whatever happened.
    let _ = unsafe { writer.ReleaseMedia() };
    result
}

fn write_prepared(
    recorder: &IDiscRecorder2,
    writer: &IDiscFormat2RawCD,
    layout: &DiscLayout,
    files: &[PathBuf],
    speed: WriteSpeed,
    progress: Sender<RawProgress>,
    cancel: Cancel,
) -> Result<(), WriteFailure> {
    let before =
        |e: windows::core::Error| write_failure(hresult(&e), owner(recorder), Writing::NotStarted);
    let limit = unsafe { writer.LastPossibleStartOfLeadout() }.map_err(before)?;
    let sector_type = sector_type(writer).map_err(before)?;
    let image = Image::build(layout, files, sector_type).map_err(before)?;
    // Every track must sit where the layout (and the carry-over the cache
    // was converted with) put it, or the disc would be wrong.
    let expected: Vec<i64> = layout
        .tracks()
        .iter()
        .map(|t| t.start_lba() as i64)
        .collect();
    if image.track_starts().map_err(before)? != expected {
        return Err(WriteFailure {
            disc: DiscState::Untouched,
            error: DriveError::Unknown(E_UNEXPECTED.0 as u32),
        });
    }
    let leadout = image.start_of_leadout().map_err(before)?;
    if leadout > i64::from(limit) {
        return Err(WriteFailure {
            disc: DiscState::Untouched,
            error: DriveError::DoesNotFit {
                holds: u64::try_from(limit).unwrap_or(0) + PREGAP,
                needs: u64::try_from(leadout).unwrap_or(0) + PREGAP,
            },
        });
    }
    let stream = image.stream().map_err(before)?;
    let requested = match speed {
        WriteSpeed::Max => -1,
        WriteSpeed::SectorsPerSecond(n) => i32::try_from(n).unwrap_or(-1),
    };
    unsafe {
        writer.SetRequestedSectorType(sector_type).map_err(before)?;
        writer
            .SetWriteSpeed(requested, VARIANT_FALSE)
            .map_err(before)?;
    }

    let sink: DDiscFormat2RawCDEvents = Sink::new(progress, cancel, Some(writer.clone())).into();
    let point = writer
        .cast::<IConnectionPointContainer>()
        .and_then(|c| unsafe { c.FindConnectionPoint(&DDiscFormat2RawCDEvents::IID) })
        .map_err(before)?;
    let cookie = unsafe { point.Advise(&sink) }.map_err(before)?;
    let written = unsafe { writer.WriteMedia(&stream) };
    let _ = unsafe { point.Unadvise(cookie) };

    let cancelled = unsafe { sink.as_impl() }.has_cancelled();
    written.map_err(|e| {
        let writing = if cancelled {
            Writing::Cancelled
        } else {
            Writing::Started
        };
        write_failure(hresult(&e), owner(recorder), writing)
    })
}

/// The subcode the image and the drive agree on: cooked when the drive
/// takes it (as the probed drive did), else P and Q only.
fn sector_type(
    writer: &IDiscFormat2RawCD,
) -> windows::core::Result<IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE> {
    let types = unsafe { variants(writer.SupportedSectorTypes()?, |v| VariantToInt32(v).ok()) };
    let cooked = IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED;
    Ok(if types.contains(&Some(cooked.0)) {
        cooked
    } else {
        IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use burnarr_project::{Length, Project, ReadState, TrackInfo, layout};
    use windows::Win32::Storage::Imapi::{
        IDiscFormat2RawCDEventArgs_Impl, IMAPI_FORMAT2_RAW_CD_WRITE_ACTION,
        IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_WRITING, IWriteEngine2EventArgs_Impl,
    };
    use windows::Win32::System::Com::DISPATCH_METHOD;
    use windows::Win32::System::Variant::VARIANT_0_0;

    use super::*;
    use crate::imapi::ComThread;

    /// A folder of its own under the temp folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("burnarr-imapi-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Three tracks a few seconds long whose ends fall mid-sector, so
    /// gapless carry-over moves every boundary.
    fn project(mode: GapMode) -> Project {
        let mut project = Project::new();
        let ids = project.add(["a.wav", "b.wav", "c.wav"].map(PathBuf::from));
        for (id, samples) in ids.into_iter().zip([176_500, 220_731, 180_005]) {
            project.set_read_state(
                id,
                ReadState::Ready(TrackInfo {
                    title: None,
                    length: Length::new(samples, 44_100),
                    channels: 2,
                }),
            );
        }
        project.set_gap_mode(mode);
        project
    }

    /// Silent cached track files, each exactly its track's sectors.
    fn track_files(dir: &TempDir, layout: &DiscLayout) -> Vec<PathBuf> {
        layout
            .tracks()
            .iter()
            .enumerate()
            .map(|(ix, track)| {
                let path = dir.0.join(format!("{:02}.pcm", ix + 1));
                std::fs::write(&path, vec![0u8; (track.sectors() * SECTOR_BYTES) as usize])
                    .unwrap();
                path
            })
            .collect()
    }

    fn imapi_starts(mode: GapMode, name: &str) -> (Vec<i64>, Vec<i64>) {
        let dir = TempDir::new(name);
        let layout = layout(&project(mode));
        let files = track_files(&dir, &layout);
        let expected = layout
            .tracks()
            .iter()
            .map(|t| t.start_lba() as i64)
            .collect();
        let starts = ComThread::spawn("burnarr image test")
            .unwrap()
            .run(move || {
                Image::build(&layout, &files, IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED)
                    .and_then(|image| image.track_starts())
            })
            .unwrap();
        (starts, expected)
    }

    #[test]
    fn the_image_puts_gapless_tracks_where_the_layout_says() {
        let (starts, expected) = imapi_starts(GapMode::Gapless, "gapless");
        assert_eq!(starts, expected);
    }

    #[test]
    fn the_image_puts_two_second_gap_tracks_where_the_layout_says() {
        let (starts, expected) = imapi_starts(GapMode::TwoSeconds, "gaps");
        assert_eq!(starts, expected);
    }

    #[test]
    fn the_image_takes_exactly_the_layouts_tracks() {
        let dir = TempDir::new("mismatch");
        let layout = layout(&project(GapMode::Gapless));
        let mut files = track_files(&dir, &layout);
        files.pop();
        let short = ComThread::spawn("burnarr image test").unwrap().run({
            let (layout, files) = (layout.clone(), files.clone());
            move || {
                Image::build(&layout, &files, IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED)
                    .err()
                    .map(|e| e.code())
            }
        });
        assert_eq!(short, Some(E_INVALIDARG));

        // A file that isn't exactly its track's sectors is refused too.
        files.push(dir.0.join("03.pcm"));
        std::fs::write(&files[2], [0u8; 4]).unwrap();
        let wrong_size = ComThread::spawn("burnarr image test")
            .unwrap()
            .run(move || {
                Image::build(&layout, &files, IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED)
                    .err()
                    .map(|e| e.code())
            });
        assert_eq!(wrong_size, Some(E_INVALIDARG));
    }

    /// Event arguments as the probed drive sent them.
    #[implement(IDiscFormat2RawCDEventArgs)]
    struct FakeArgs {
        start_lba: i32,
        sector_count: i32,
        last_written_lba: i32,
    }

    impl IDiscFormat2RawCDEventArgs_Impl for FakeArgs_Impl {
        fn CurrentAction(&self) -> windows::core::Result<IMAPI_FORMAT2_RAW_CD_WRITE_ACTION> {
            Ok(IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_WRITING)
        }
        // The probe saw these fixed at 10 and 30 whatever happened.
        fn ElapsedTime(&self) -> windows::core::Result<i32> {
            Ok(10)
        }
        fn RemainingTime(&self) -> windows::core::Result<i32> {
            Ok(30)
        }
    }

    impl IWriteEngine2EventArgs_Impl for FakeArgs_Impl {
        fn StartLba(&self) -> windows::core::Result<i32> {
            Ok(self.start_lba)
        }
        fn SectorCount(&self) -> windows::core::Result<i32> {
            Ok(self.sector_count)
        }
        fn LastReadLba(&self) -> windows::core::Result<i32> {
            Ok(self.last_written_lba + 208)
        }
        fn LastWrittenLba(&self) -> windows::core::Result<i32> {
            Ok(self.last_written_lba)
        }
        fn TotalSystemBuffer(&self) -> windows::core::Result<i32> {
            Ok(524_288)
        }
        fn UsedSystemBuffer(&self) -> windows::core::Result<i32> {
            Ok(509_184)
        }
        fn FreeSystemBuffer(&self) -> windows::core::Result<i32> {
            Ok(15_104)
        }
    }

    impl IDispatch_Impl for FakeArgs_Impl {
        fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
            Ok(0)
        }
        fn GetTypeInfo(&self, _: u32, _: u32) -> windows::core::Result<ITypeInfo> {
            Err(E_NOTIMPL.into())
        }
        fn GetIDsOfNames(
            &self,
            _: *const GUID,
            _: *const PCWSTR,
            _: u32,
            _: u32,
            _: *mut i32,
        ) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn Invoke(
            &self,
            _: i32,
            _: *const GUID,
            _: u32,
            _: DISPATCH_FLAGS,
            _: *const DISPPARAMS,
            _: *mut VARIANT,
            _: *mut EXCEPINFO,
            _: *mut u32,
        ) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
    }

    fn variant(dispatch: Option<IDispatch>) -> VARIANT {
        let mut v = VARIANT::default();
        unsafe {
            let inner: &mut VARIANT_0_0 = &mut v.Anonymous.Anonymous;
            inner.vt = VT_DISPATCH;
            inner.Anonymous.pdispVal = std::mem::ManuallyDrop::new(dispatch);
        }
        v
    }

    /// Calls the sink the way IMAPI2 does: `Invoke(512, [progress, object])`.
    fn invoke(sink: &DDiscFormat2RawCDEvents, dispid: u32, last_written_lba: i32) {
        let args: IDiscFormat2RawCDEventArgs = FakeArgs {
            start_lba: -11_634,
            sector_count: 22_884,
            last_written_lba,
        }
        .into();
        let args: IDispatch = args.cast().unwrap();
        let mut argv = [variant(Some(args)), variant(None)];
        let params = DISPPARAMS {
            rgvarg: argv.as_mut_ptr(),
            rgdispidNamedArgs: std::ptr::null_mut(),
            cArgs: 2,
            cNamedArgs: 0,
        };
        let dispatch: IDispatch = sink.cast().unwrap();
        unsafe {
            dispatch
                .Invoke(
                    dispid as i32,
                    &GUID::zeroed(),
                    0,
                    DISPATCH_METHOD,
                    &params,
                    None,
                    None,
                    None,
                )
                .unwrap();
            for v in &mut argv {
                windows::Win32::System::Variant::VariantClear(v).unwrap();
            }
        }
    }

    #[test]
    fn the_sink_passes_on_each_progress_event_from_invoke() {
        let (tx, rx) = channel();
        let sink: DDiscFormat2RawCDEvents = Sink::new(tx, Cancel::default(), None).into();
        invoke(&sink, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE, -11_037);
        invoke(&sink, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE, 11_249);
        let got: Vec<RawProgress> = rx.try_iter().collect();
        assert_eq!(
            got,
            [-11_037, 11_249].map(|last_written_lba| RawProgress {
                start_lba: -11_634,
                sector_count: 22_884,
                last_written_lba,
            })
        );
        assert!(!unsafe { sink.as_impl() }.has_cancelled());
    }

    #[test]
    fn the_sink_ignores_other_dispids() {
        let (tx, rx) = channel();
        let sink: DDiscFormat2RawCDEvents = Sink::new(tx, Cancel::default(), None).into();
        invoke(&sink, 7, -11_037);
        assert_eq!(rx.try_iter().count(), 0);
    }

    #[test]
    fn once_cancelled_the_next_event_cancels_the_write() {
        let (tx, rx) = channel();
        let cancel = Cancel::default();
        let sink: DDiscFormat2RawCDEvents = Sink::new(tx, cancel.clone(), None).into();
        invoke(&sink, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE, -11_037);
        assert!(!unsafe { sink.as_impl() }.has_cancelled());
        cancel.set();
        invoke(&sink, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE, -10_725);
        assert!(unsafe { sink.as_impl() }.has_cancelled());
        // The event itself still counts as progress.
        assert_eq!(rx.try_iter().count(), 2);
    }
}
