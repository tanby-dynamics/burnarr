//! Writing a disc through IMAPI2's raw disc-at-once writer, the way the
//! probe (#13) burned its gapless test disc: `IRawCDImageCreator` builds the
//! image from one stream per cached track, `IDiscFormat2RawCD::WriteMedia`
//! writes it, and progress arrives through the sink's `IDispatch::Invoke`.
//!
//! Everything here runs on the write's own COM thread (see
//! `ImapiDrive::write`); progress goes back to the burn thread over a
//! channel, because `WriteMedia` blocks this thread until the drive is done.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};

use burnarr_project::{DiscLayout, GapMode, SAMPLES_PER_SECTOR};
use windows::Win32::Foundation::{
    E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
    STG_E_INVALIDPOINTER, VARIANT_FALSE, VARIANT_TRUE,
};
use windows::Win32::Storage::Imapi::{
    DDiscFormat2RawCDEvents, DDiscFormat2RawCDEvents_Impl, DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE,
    IDiscFormat2RawCD, IDiscFormat2RawCDEventArgs, IDiscRecorder2, IMAPI_CD_SECTOR_AUDIO,
    IRawCDImageCreator, MsftRawCDImageCreator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IConnectionPointContainer,
    IDispatch, IDispatch_Impl, ISequentialStream_Impl, IStream, IStream_Impl, ITypeInfo, LOCKTYPE,
    STATFLAG, STATFLAG_NONAME, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows::core::{AsImpl, BSTR, GUID, HRESULT, HSTRING, Interface, PCWSTR, Ref, implement};

use super::status::{Subcode, Writing, cd_text_subcode, plain_subcode, write_failure};
use super::{CLIENT_NAME, hresult, owner, raw_writer, recorder, subcodes};
use crate::RawProgress;
use crate::cd_text::{CdText, SUBCODE_PER_SECTOR};
use crate::drive::{BurnContent, Cancel, CdTextOutcome, DiscState, DriveError, WriteFailure};
use crate::setup::WriteSpeed;

/// Bytes in a sector of CD audio.
const SECTOR_BYTES: u64 = SAMPLES_PER_SECTOR * 4;

/// The 2-second pregap before track 1, which `holds` and `needs` count.
const PREGAP: u64 = 150;

/// Sectors of lead-in at the front of IMAPI2's image, before the pregap:
/// 5 minutes, MSF 95:00:00 (where `WriteMedia` says an image starts) to
/// 99:59:74. A disc's own lead-in is shorter, so the drive starts partway in.
const IMAGE_LEAD_IN: i64 = 5 * 60 * 75;

/// Bytes a sector takes in an image with P to W subcode.
const SECTOR_WITH_SUBCODE: u64 = SECTOR_BYTES + SUBCODE_PER_SECTOR as u64;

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
        subcode: Subcode,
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
            creator.SetResultingImageType(subcode.sector_type())?;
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

    /// The finished image with `text` in the lead-in of a disc the drive
    /// writes from LBA `start`. The image must have P to W subcode.
    ///
    /// What `AddSubcodeRWGenerator` does, from Microsoft Learn: 96 bytes a
    /// sector, P and Q clear, for every sector of the image (lead-in and
    /// lead-out included), given any time before `CreateResultImage`.
    ///
    /// Seen against imapi2.dll 10.0.26100: it ORs each byte into the image
    /// as it is, the same for cooked and raw, leaving its own P and Q. But
    /// it only ever calls `Read`, never `Seek` or `Stat`: each sector read
    /// from the image takes the stream's next 96 bytes, wherever in the
    /// image it is. `CreateResultImage` takes two sectors, then `WriteMedia`
    /// seeks the image to the disc's own lead-in, and the stream doesn't
    /// follow. So the stream starts with that lead-in's CD-Text, not with
    /// the image's. The CD-Text ends two sectors early, which costs nothing
    /// (the packs have gone round thousands of times) and keeps it out of
    /// the pregap.
    ///
    /// Still a guess, until a disc is read in a CD-Text player: that
    /// `WriteMedia` reads the image once, in order, after one seek, and that
    /// the drive puts the subcode on the disc as it's given. Should it read
    /// the image some other way, the CD-Text may land elsewhere or run out,
    /// but the audio, P and Q stay right (see [`LeadInSubcode`]).
    fn stream_with_cd_text(&self, text: &CdText, start: i64) -> windows::core::Result<IStream> {
        let mut stat = STATSTG::default();
        unsafe { self.stream()?.Stat(&mut stat, STATFLAG_NONAME)? };
        let subcode: IStream = LeadInSubcode {
            cd_text: lead_in_subcode(text, start).ok_or(E_UNEXPECTED)?,
            size: stat.cbSize / SECTOR_WITH_SUBCODE * SUBCODE_PER_SECTOR as u64,
            position: Mutex::new(0),
        }
        .into();
        unsafe { self.creator.AddSubcodeRWGenerator(&subcode)? };
        self.stream()
    }
}

/// The R-W subcode burnarr hands IMAPI2: the lead-in's CD-Text, then zeros
/// for as long as it's read. Every read is filled, whatever the size it
/// reports, so IMAPI2 never runs out of subcode. IMAPI2 doesn't check for
/// that: it would go on with whatever its buffer held, and corrupt the
/// image's P and Q.
#[implement(IStream)]
struct LeadInSubcode {
    cd_text: Vec<u8>,
    /// The bytes `Stat` reports: 96 for each sector of the image, as
    /// Microsoft Learn asks. The zeros don't stop there.
    size: u64,
    position: Mutex<u64>,
}

impl ISequentialStream_Impl for LeadInSubcode_Impl {
    fn Read(&self, buffer: *mut c_void, len: u32, read: *mut u32) -> HRESULT {
        if buffer.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        let mut position = self.position.lock().unwrap_or_else(PoisonError::into_inner);
        let text = usize::try_from(*position)
            .ok()
            .and_then(|from| self.cd_text.get(from..))
            .unwrap_or_default();
        let text = &text[..text.len().min(len as usize)];
        // SAFETY: the caller gives `len` writable bytes at `buffer`, which
        // may be uninitialised, so they're only written; `read` is null or
        // the caller's u32 to fill.
        unsafe {
            let buffer = buffer.cast::<u8>();
            buffer.write_bytes(0, len as usize);
            buffer.copy_from_nonoverlapping(text.as_ptr(), text.len());
            if !read.is_null() {
                read.write(len);
            }
        }
        *position = position.saturating_add(len.into());
        S_OK
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for LeadInSubcode_Impl {
    fn Seek(&self, by: i64, origin: STREAM_SEEK, to: *mut u64) -> windows::core::Result<()> {
        let mut position = self.position.lock().unwrap_or_else(PoisonError::into_inner);
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *position,
            STREAM_SEEK_END => self.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *position = base.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        if !to.is_null() {
            // SAFETY: not null, so the caller's u64 to fill.
            unsafe { to.write(*position) };
        }
        Ok(())
    }

    fn Stat(&self, stat: *mut STATSTG, _: &STATFLAG) -> windows::core::Result<()> {
        if stat.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        // SAFETY: not null, so the caller's STATSTG to fill.
        unsafe {
            stat.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.size,
                ..Default::default()
            })
        };
        Ok(())
    }

    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(
        &self,
        _: Ref<IStream>,
        _: u64,
        _: *mut u64,
        _: *mut u64,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows::core::Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows::core::Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        Err(E_NOTIMPL.into())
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
    content: &BurnContent,
    speed: WriteSpeed,
    progress: Sender<RawProgress>,
    cancel: Cancel,
) -> Result<CdTextOutcome, WriteFailure> {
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
    let result = write_prepared(&recorder, &writer, content, speed, progress, cancel);
    // The drive is burnarr's until this, whatever happened.
    let _ = unsafe { writer.ReleaseMedia() };
    result
}

fn write_prepared(
    recorder: &IDiscRecorder2,
    writer: &IDiscFormat2RawCD,
    content: &BurnContent,
    speed: WriteSpeed,
    progress: Sender<RawProgress>,
    cancel: Cancel,
) -> Result<CdTextOutcome, WriteFailure> {
    let before =
        |e: windows::core::Error| write_failure(hresult(&e), owner(recorder), Writing::NotStarted);
    let limit = unsafe { writer.LastPossibleStartOfLeadout() }.map_err(before)?;
    let taken = subcodes(writer).map_err(before)?;
    let ready = |subcode, cd_text| ready_image(writer, content, subcode, cd_text, limit, before);
    // CD-Text never stops a burn. Nothing has reached the disc yet, so
    // whatever goes wrong with it, the burn starts over without, through the
    // same calls as a burn with no CD-Text.
    let with_cd_text = content
        .cd_text
        .as_ref()
        .zip(cd_text_subcode(&taken))
        .and_then(|(text, subcode)| ready(subcode, Some(text)).ok());
    let ((_image, stream), outcome) = match with_cd_text {
        Some(image) => (image, CdTextOutcome::Sent),
        None => (ready(plain_subcode(&taken), None)?, CdTextOutcome::LeftOut),
    };
    let requested = match speed {
        WriteSpeed::Max => -1,
        WriteSpeed::SectorsPerSecond(n) => i32::try_from(n).unwrap_or(-1),
    };
    unsafe { writer.SetWriteSpeed(requested, VARIANT_FALSE) }.map_err(before)?;

    let sink: DDiscFormat2RawCDEvents = Sink::new(progress, cancel, Some(writer.clone())).into();
    let point = writer
        .cast::<IConnectionPointContainer>()
        .and_then(|c| unsafe { c.FindConnectionPoint(&DDiscFormat2RawCDEvents::IID) })
        .map_err(before)?;
    let cookie = unsafe { point.Advise(&sink) }.map_err(before)?;
    let written = unsafe { writer.WriteMedia(&stream) };
    let _ = unsafe { point.Unadvise(cookie) };

    let cancelled = unsafe { sink.as_impl() }.has_cancelled();
    written.map(|()| outcome).map_err(|e| {
        let writing = if cancelled {
            Writing::Cancelled
        } else {
            Writing::Started
        };
        write_failure(hresult(&e), owner(recorder), writing)
    })
}

/// Checks `image` against the layout and the disc's `limit`, the last LBA
/// its lead-out can start at.
fn check_image(
    image: &Image,
    layout: &DiscLayout,
    limit: i32,
    before: impl Fn(windows::core::Error) -> WriteFailure,
) -> Result<(), WriteFailure> {
    // Every track must sit where the layout (and the carry-over the cache
    // was converted with) put it, or the disc would be wrong.
    let expected: Vec<i64> = layout
        .tracks()
        .iter()
        .map(|t| t.start_lba() as i64)
        .collect();
    if image.track_starts().map_err(&before)? != expected {
        return Err(WriteFailure {
            disc: DiscState::Untouched,
            error: DriveError::Unknown(E_UNEXPECTED.0 as u32),
        });
    }
    let leadout = image.start_of_leadout().map_err(&before)?;
    if leadout > i64::from(limit) {
        return Err(WriteFailure {
            disc: DiscState::Untouched,
            error: DriveError::DoesNotFit {
                holds: u64::try_from(limit).unwrap_or(0) + PREGAP,
                needs: u64::try_from(leadout).unwrap_or(0) + PREGAP,
            },
        });
    }
    Ok(())
}

/// The image of `content` with `subcode`, checked, its stream ready for
/// `WriteMedia`, and the writer set to that subcode. With `cd_text`, it's in
/// the lead-in.
fn ready_image(
    writer: &IDiscFormat2RawCD,
    content: &BurnContent,
    subcode: Subcode,
    cd_text: Option<&CdText>,
    limit: i32,
    before: impl Fn(windows::core::Error) -> WriteFailure,
) -> Result<(Image, IStream), WriteFailure> {
    let image = Image::build(&content.layout, &content.track_files, subcode).map_err(&before)?;
    check_image(&image, &content.layout, limit, &before)?;
    let stream = match cd_text {
        None => image.stream(),
        // Where the drive starts writing this disc's lead-in. A guess that
        // it's the StartLba the progress events report (-11,634 on the
        // probed disc): Microsoft Learn says only "the start of the next
        // write operation ... can be negative for blank media".
        Some(text) => unsafe { writer.StartOfNextSession() }
            .and_then(|start| image.stream_with_cd_text(text, start.into())),
    }
    .map_err(&before)?;
    unsafe { writer.SetRequestedSectorType(subcode.sector_type()) }.map_err(&before)?;
    Ok((image, stream))
}
/// The R-W subcode for the lead-in of a disc the drive writes from LBA
/// `start`: CD-Text, as far as the pregap. `None` when `start` isn't in the
/// image's lead-in.
fn lead_in_subcode(text: &CdText, start: i64) -> Option<Vec<u8>> {
    let first = -(PREGAP as i64) - IMAGE_LEAD_IN;
    if !(first..-(PREGAP as i64)).contains(&start) {
        return None;
    }
    let lead_in = usize::try_from(-(PREGAP as i64) - start).ok()?;
    Some(text.subcode(lead_in))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use burnarr_project::{AdaptedText, Length, Project, ReadState, TrackInfo, layout};
    use windows::Win32::Storage::Imapi::{
        IDiscFormat2RawCDEventArgs_Impl, IMAPI_FORMAT2_RAW_CD_WRITE_ACTION,
        IMAPI_FORMAT2_RAW_CD_WRITE_ACTION_WRITING, IWriteEngine2EventArgs_Impl,
    };
    use windows::Win32::System::Com::DISPATCH_METHOD;
    use windows::Win32::System::Variant::VARIANT_0_0;

    use super::*;
    use crate::cd_text::{DiscText, PACK_LEN, TitleAndArtist};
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
                    artist: None,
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
                Image::build(&layout, &files, Subcode::Cooked)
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
                Image::build(&layout, &files, Subcode::Cooked)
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
                Image::build(&layout, &files, Subcode::Cooked)
                    .err()
                    .map(|e| e.code())
            });
        assert_eq!(wrong_size, Some(E_INVALIDARG));
    }

    /// Reads `image` from `lba` on, as `WriteMedia` does: one seek, then in
    /// order. Each sector's audio and its 96 bytes of subcode.
    fn read_from(image: &IStream, lba: i64, sectors: usize) -> Vec<(Vec<u8>, Vec<u8>)> {
        let sector = SECTOR_WITH_SUBCODE as usize;
        let at = (lba + PREGAP as i64 + IMAGE_LEAD_IN) * sector as i64;
        let mut bytes = vec![0u8; sectors * sector];
        unsafe {
            image.Seek(at, STREAM_SEEK_SET, None).unwrap();
            for chunk in bytes.chunks_mut(27 * sector) {
                let mut got = 0;
                image
                    .Read(
                        chunk.as_mut_ptr().cast(),
                        chunk.len() as u32,
                        Some(&mut got),
                    )
                    .unwrap();
                assert_eq!(got as usize, chunk.len());
            }
        }
        bytes
            .chunks(sector)
            .map(|s| {
                let (audio, subcode) = s.split_at(SECTOR_BYTES as usize);
                (audio.to_vec(), subcode.to_vec())
            })
            .collect()
    }

    /// The CD-Text packs in sectors' subcode: R to W, six bits a byte.
    fn packs(sectors: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        sectors
            .iter()
            .flat_map(|(_, subcode)| subcode.chunks(4))
            .flat_map(|s| {
                let bits = s
                    .iter()
                    .fold(0u32, |bits, &b| bits << 6 | u32::from(b & 0x3F));
                let [_, a, b, c] = bits.to_be_bytes();
                [a, b, c]
            })
            .collect()
    }

    /// Where the probed drive started a blank 80-minute CD-R's lead-in.
    const START: i64 = -11_634;

    /// Sectors from `lba` to the end of `image`, its lead-out included.
    fn sectors_from(image: &IStream, lba: i64) -> usize {
        let mut stat = STATSTG::default();
        unsafe { image.Stat(&mut stat, STATFLAG_NONAME).unwrap() };
        let sectors = (stat.cbSize / SECTOR_WITH_SUBCODE) as i64;
        usize::try_from(sectors - (lba + PREGAP as i64 + IMAGE_LEAD_IN)).unwrap()
    }

    /// What a disc of three tracks says: each title and artist as `read`
    /// gives it, so none of it needs adapting.
    fn disc_text() -> DiscText<String> {
        let pair = |title: &str, artist: &str| TitleAndArtist {
            title: title.to_owned(),
            artist: artist.to_owned(),
        };
        DiscText {
            album: pair("Road Trip '26", "Various"),
            tracks: vec![
                pair("Café del Mar", "Señor Müller"),
                pair("02 denim heart", "Various"),
                pair("Closer", "Mia"),
            ],
        }
    }

    fn cd_text(disc: &DiscText<String>) -> CdText {
        let adapted = |text: &TitleAndArtist<String>| TitleAndArtist {
            title: AdaptedText::adapt(&text.title),
            artist: AdaptedText::adapt(&text.artist),
        };
        CdText::encode(&DiscText {
            album: adapted(&disc.album),
            tracks: disc.tracks.iter().map(adapted).collect(),
        })
        .unwrap()
    }

    /// The image of a disc whose lead-in starts at `start`, read from there
    /// to the end of the lead-out, then all over again: CD-Text fills the
    /// lead-in the first time, and otherwise both reads are just what
    /// they'd be without it.
    fn cd_text_lands_in_the_lead_in(subcode: Subcode, start: i64, name: &str) {
        let dir = TempDir::new(name);
        let layout = layout(&project(GapMode::Gapless));
        let files = track_files(&dir, &layout);
        let text = cd_text(&disc_text());
        let (with, plain) = ComThread::spawn("burnarr image test")
            .unwrap()
            .run(move || {
                let read_twice = |image: &IStream| {
                    let count = sectors_from(image, start);
                    [(); 2].map(|()| read_from(image, start, count))
                };
                let image = Image::build(&layout, &files, subcode).unwrap();
                let plain = read_twice(&image.stream().unwrap());
                let image = Image::build(&layout, &files, subcode).unwrap();
                let with = read_twice(&image.stream_with_cd_text(&text, start).unwrap());
                (with, plain)
            });

        let lead_in = (-(PREGAP as i64) - start) as usize;
        // The packs fill the lead-in but for its last two sectors at most.
        let all = packs(&with[0][..lead_in - 2]);
        // They go round and round, and from the earliest starts the image
        // has already taken the first few: read from the next pack 0.
        let from = all.chunks(PACK_LEN).position(|p| p[2] == 0).unwrap();
        assert_eq!(crate::cd_text::read(&all[from * PACK_LEN..]), disc_text());
        assert!(
            all.chunks(PACK_LEN)
                .all(|p| matches!(p[0], 0x80 | 0x81 | 0x8F))
        );
        // None in the pregap, the tracks or the lead-out.
        assert!(packs(&with[0][lead_in..]).iter().all(|&b| b == 0));
        // Reading on past the subcode's size gets none, and no rubbish.
        assert!(packs(&with[1]).iter().all(|&b| b == 0));
        // The audio and the P and Q subcode are as they are without it.
        for (with, plain) in with.iter().zip(&plain) {
            assert_eq!(with.len(), plain.len());
            for (with, plain) in with.iter().zip(plain) {
                assert!(with.0 == plain.0);
                assert!(with.1.iter().zip(&plain.1).all(|(a, b)| a & 0xC0 == *b));
            }
        }
    }

    /// `CreateResultImage` takes two sectors of subcode, so from the image's
    /// first sector even one read asks for more than the image has sectors.
    ///
    /// Not from its second (-22,649), though that would too: IMAPI2's first
    /// seek to it sometimes lands on the first sector instead, with or
    /// without CD-Text. No other start tried did that, a real disc's
    /// included.
    #[test]
    fn cd_text_is_safe_however_early_the_lead_in_starts() {
        cd_text_lands_in_the_lead_in(Subcode::Raw, -22_650, "early");
    }

    #[test]
    fn the_image_carries_raw_cd_text_in_the_lead_in_and_nowhere_else() {
        cd_text_lands_in_the_lead_in(Subcode::Raw, START, "raw-text");
    }

    #[test]
    fn the_image_carries_cooked_cd_text_in_the_lead_in_and_nowhere_else() {
        cd_text_lands_in_the_lead_in(Subcode::Cooked, START, "cooked-text");
    }

    #[test]
    fn cd_text_is_refused_when_the_lead_ins_start_makes_no_sense() {
        let text = cd_text(&disc_text());
        for start in [0, -150, -22_651] {
            assert_eq!(lead_in_subcode(&text, start), None, "{start}");
        }
        let subcode = lead_in_subcode(&text, START).unwrap();
        assert_eq!(subcode.len(), 11_484 * 96);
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
