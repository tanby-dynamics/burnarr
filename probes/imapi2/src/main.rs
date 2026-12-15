//! Throwaway probe for the burnarr ticket "Probe IMAPI2 on a real drive".
//!
//! imapi2-probe status
//!     Read-only. Reports every drive: identity, profiles, which IMAPI2 writers
//!     support it and the current disc, media state bits, write speeds, sector
//!     types, and the connection-point interfaces the raw-CD writer exposes.
//!
//! imapi2-probe burn <drive-index> --yes [--gaps]
//!     Burns a 1-minute, 3-track test disc through IDiscFormat2RawCD (disc-at-once),
//!     gapless unless --gaps. The audio is one continuous 440 Hz tone split into
//!     three 20 s tracks, so a gap or click at a track boundary is audible. Every
//!     progress event is printed and written to progress.csv, tagged with the path
//!     it arrived by (vtable `Update` or `IDispatch::Invoke`).

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::*,
        Storage::Imapi::*,
        System::{Com::*, Ole::*, Variant::*},
        UI::Shell::SHCreateStreamOnFileEx,
    },
    core::*,
};

const SECTOR_BYTES: usize = 2352;
const FRAMES_PER_SECTOR: usize = 588;
const TRACK_SECTORS: usize = 20 * 75;
const TRACKS: usize = 3;

macro_rules! show {
    ($label:expr, $e:expr) => {
        match $e {
            Ok(v) => println!("    {:<34} {}", $label, v),
            Err(e) => println!("    {:<34} {}", $label, err(&e)),
        }
    };
}

fn err(e: &Error) -> String {
    format!("ERROR {:#010x} {}", e.code().0 as u32, e.message())
}

fn yes(b: VARIANT_BOOL) -> String {
    (b.0 != 0).to_string()
}

fn physical(t: IMAPI_MEDIA_PHYSICAL_TYPE) -> String {
    let name = match t.0 {
        0 => "UNKNOWN",
        1 => "CDROM",
        2 => "CDR",
        3 => "CDRW",
        _ => "other",
    };
    format!("{} ({})", t.0, name)
}

fn media_status(s: IMAPI_FORMAT2_DATA_MEDIA_STATE) -> String {
    let bits = [
        (0x1, "OVERWRITE_ONLY/RANDOMLY_WRITABLE"),
        (0x2, "BLANK"),
        (0x4, "APPENDABLE"),
        (0x8, "FINAL_SESSION"),
        (0x400, "DAMAGED"),
        (0x800, "ERASE_REQUIRED"),
        (0x1000, "NON_EMPTY_SESSION"),
        (0x2000, "WRITE_PROTECTED"),
        (0x4000, "FINALIZED"),
        (0x8000, "UNSUPPORTED_MEDIA"),
    ];
    let names: Vec<_> = bits
        .iter()
        .filter(|(b, _)| s.0 & b != 0)
        .map(|(_, n)| *n)
        .collect();
    format!("{:#06x} [{}]", s.0, names.join(" | "))
}

fn sector_type(t: i32) -> String {
    let name = match t {
        1 => "PQ_ONLY",
        2 => "COOKED",
        3 => "RAW",
        _ => "other",
    };
    format!("{t} ({name})")
}

/// Copies every element out of a one-dimensional SAFEARRAY of VARIANTs and destroys it.
unsafe fn variants(psa: *mut SAFEARRAY) -> Result<Vec<VARIANT>> {
    unsafe {
        if psa.is_null() {
            return Ok(vec![]);
        }
        let vt = SafeArrayGetVartype(psa)?;
        if vt != VT_VARIANT {
            let _ = SafeArrayDestroy(psa);
            return Err(Error::new(E_UNEXPECTED, format!("SAFEARRAY of vt {}", vt.0)));
        }
        let lo = SafeArrayGetLBound(psa, 1)?;
        let hi = SafeArrayGetUBound(psa, 1)?;
        let mut out = Vec::new();
        for i in lo..=hi {
            let mut v: VARIANT = core::mem::zeroed();
            SafeArrayGetElement(psa, &i, &mut v as *mut VARIANT as *mut _)?;
            out.push(v);
        }
        SafeArrayDestroy(psa)?;
        Ok(out)
    }
}

unsafe fn vtext(v: &VARIANT) -> String {
    unsafe {
        if let Ok(i) = VariantToInt32(v) {
            return i.to_string();
        }
        match VariantToStringAlloc(v) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            }
            Err(e) => format!("<vt {} {}>", v.Anonymous.Anonymous.vt.0, err(&e)),
        }
    }
}

unsafe fn vdispatch(v: &VARIANT) -> Option<IDispatch> {
    unsafe {
        if v.Anonymous.Anonymous.vt == VT_DISPATCH {
            (*v.Anonymous.Anonymous.Anonymous.pdispVal).clone()
        } else {
            None
        }
    }
}

unsafe fn list(psa: Result<*mut SAFEARRAY>, f: impl Fn(&VARIANT) -> String) -> Result<String> {
    unsafe {
        let vs = variants(psa?)?;
        Ok(format!("[{}]", vs.iter().map(f).collect::<Vec<_>>().join(", ")))
    }
}

fn main() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("status") | None => status(),
        Some("toc") => toc(args.get(1).map(String::as_str).unwrap_or("H")),
        Some("burn") => {
            let index: i32 = args
                .get(1)
                .and_then(|a| a.parse().ok())
                .expect("usage: burn <drive-index> --yes [--gaps]");
            if !args.iter().any(|a| a == "--yes") {
                eprintln!("burn writes the disc in drive {index}; pass --yes to go ahead");
                std::process::exit(2);
            }
            burn(index, args.iter().any(|a| a == "--gaps"))
        }
        Some(other) => {
            eprintln!("unknown command {other}");
            std::process::exit(2);
        }
    }
}

/// Reads the disc's table of contents with IOCTL_CDROM_READ_TOC (format 0, MSF addresses).
fn toc(letter: &str) -> Result<()> {
    use windows::Win32::{Storage::FileSystem::*, System::IO::DeviceIoControl};
    unsafe {
        let h = CreateFileW(
            &HSTRING::from(format!(r"\\.\{letter}:")),
            0x8000_0000, // GENERIC_READ
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )?;
        let mut buf = [0u8; 804];
        let mut got = 0u32;
        DeviceIoControl(h, 0x0002_4000, None, 0, Some(buf.as_mut_ptr() as _), buf.len() as u32, Some(&mut got), None)?;
        let _ = CloseHandle(h);
        let (first, last) = (buf[2], buf[3]);
        println!("tracks {first}..{last}");
        // One entry per track plus the lead-out (0xAA). Control is the low nibble on MSVC.
        for i in 0..=(last - first + 1) as usize {
            let d = &buf[4 + i * 8..12 + i * 8];
            let (m, s, f) = (d[5] as i32, d[6] as i32, d[7] as i32);
            let lba = (m * 60 + s) * 75 + f - 150;
            let label = if d[2] == 0xAA { "lead-out".to_string() } else { format!("track {}", d[2]) };
            println!("  {label:<9} control {:#x} adr {} start {m:02}:{s:02}:{f:02} = LBA {lba}", d[1] & 0xF, d[1] >> 4);
        }
    }
    Ok(())
}

unsafe fn recorder(master: &IDiscMaster2, index: i32) -> Result<(BSTR, IDiscRecorder2)> {
    unsafe {
        let id = master.get_Item(index)?;
        let rec: IDiscRecorder2 = CoCreateInstance(&MsftDiscRecorder2, None, CLSCTX_ALL)?;
        rec.InitializeDiscRecorder(&id)?;
        Ok((id, rec))
    }
}

fn status() -> Result<()> {
    unsafe {
        let master: IDiscMaster2 = CoCreateInstance(&MsftDiscMaster2, None, CLSCTX_ALL)?;
        show!("IsSupportedEnvironment", master.IsSupportedEnvironment().map(yes));
        let count = master.Count()?;
        println!("drives: {count}");
        for i in 0..count {
            let (id, rec) = recorder(&master, i)?;
            println!("\n[{i}] {id}");
            show!("VendorId", rec.VendorId());
            show!("ProductId", rec.ProductId());
            show!("ProductRevision", rec.ProductRevision());
            show!("VolumePathNames", list(rec.VolumePathNames(), |v| vtext(v)));
            show!(
                "SupportedProfiles",
                list(rec.SupportedProfiles(), |v| format!("{:#06x}", VariantToInt32(v).unwrap_or(-1)))
            );
            show!(
                "CurrentProfiles",
                list(rec.CurrentProfiles(), |v| format!("{:#06x}", VariantToInt32(v).unwrap_or(-1)))
            );

            println!("  IDiscFormat2RawCD (disc-at-once)");
            let raw: IDiscFormat2RawCD = CoCreateInstance(&MsftDiscFormat2RawCD, None, CLSCTX_ALL)?;
            show!("IsRecorderSupported", raw.IsRecorderSupported(&rec).map(yes));
            show!("IsCurrentMediaSupported", raw.IsCurrentMediaSupported(&rec).map(yes));
            show!("SetRecorder", raw.SetRecorder(&rec).map(|_| "ok"));
            show!("CurrentPhysicalMediaType", raw.CurrentPhysicalMediaType().map(physical));
            show!("MediaPhysicallyBlank", raw.MediaPhysicallyBlank().map(yes));
            show!("MediaHeuristicallyBlank", raw.MediaHeuristicallyBlank().map(yes));
            show!(
                "SupportedSectorTypes (unprepared)",
                list(raw.SupportedSectorTypes(), |v| sector_type(VariantToInt32(v).unwrap_or(-1)))
            );
            show!("SupportedWriteSpeeds", list(raw.SupportedWriteSpeeds(), |v| vtext(v)));
            show!(
                "SupportedWriteSpeedDescriptors",
                list(raw.SupportedWriteSpeedDescriptors(), |v| match vdispatch(v)
                    .and_then(|d| d.cast::<IWriteSpeedDescriptor>().ok())
                {
                    Some(d) => format!(
                        "{} sps {} cav={}",
                        d.WriteSpeed().unwrap_or(-1),
                        d.MediaType().map(physical).unwrap_or_default(),
                        d.RotationTypeIsPureCAV().map(yes).unwrap_or_default()
                    ),
                    None => vtext(v),
                })
            );
            let cpc: IConnectionPointContainer = raw.cast()?;
            let points = cpc.EnumConnectionPoints()?;
            loop {
                let mut cp = [None];
                let mut n = 0;
                if points.Next(&mut cp, &mut n) != S_OK || n == 0 {
                    break;
                }
                let iid = cp[0].take().unwrap().GetConnectionInterface()?;
                let what = if iid == DDiscFormat2RawCDEvents::IID {
                    "DDiscFormat2RawCDEvents"
                } else if iid == IDispatch::IID {
                    "IDispatch"
                } else {
                    "other"
                };
                println!("    {:<34} {iid:?} ({what})", "connection point");
            }

            println!("  IDiscFormat2TrackAtOnce");
            let tao: IDiscFormat2TrackAtOnce =
                CoCreateInstance(&MsftDiscFormat2TrackAtOnce, None, CLSCTX_ALL)?;
            show!("IsRecorderSupported", tao.IsRecorderSupported(&rec).map(yes));
            show!("IsCurrentMediaSupported", tao.IsCurrentMediaSupported(&rec).map(yes));

            println!("  IDiscFormat2Data");
            let data: IDiscFormat2Data = CoCreateInstance(&MsftDiscFormat2Data, None, CLSCTX_ALL)?;
            show!("IsRecorderSupported", data.IsRecorderSupported(&rec).map(yes));
            show!("IsCurrentMediaSupported", data.IsCurrentMediaSupported(&rec).map(yes));
            show!("SetRecorder", data.SetRecorder(&rec).map(|_| "ok"));
            show!("CurrentPhysicalMediaType", data.CurrentPhysicalMediaType().map(physical));
            show!("CurrentMediaStatus", data.CurrentMediaStatus().map(media_status));
            show!("MediaPhysicallyBlank", data.MediaPhysicallyBlank().map(yes));
            show!("TotalSectorsOnMedia", data.TotalSectorsOnMedia());
            show!("FreeSectorsOnMedia", data.FreeSectorsOnMedia());
            show!("NextWritableAddress", data.NextWritableAddress());
            show!("StartAddressOfPreviousSession", data.StartAddressOfPreviousSession());
            show!("LastWrittenAddressOfPreviousSession", data.LastWrittenAddressOfPreviousSession());
        }
    }
    Ok(())
}

/// One continuous 440 Hz tone at -12 dBFS, split into whole-sector tracks.
fn write_tracks(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    fs::create_dir_all(dir)?;
    let frames = TRACK_SECTORS * FRAMES_PER_SECTOR;
    let mut n: u64 = 0;
    let mut paths = Vec::new();
    for t in 1..=TRACKS {
        let mut buf = Vec::with_capacity(frames * 4);
        for _ in 0..frames {
            let phase = 2.0 * std::f64::consts::PI * 440.0 * n as f64 / 44_100.0;
            let s = (phase.sin() * 0.25 * i16::MAX as f64).round() as i16;
            buf.extend_from_slice(&s.to_le_bytes());
            buf.extend_from_slice(&s.to_le_bytes());
            n += 1;
        }
        assert_eq!(buf.len(), TRACK_SECTORS * SECTOR_BYTES);
        let path = dir.join(format!("track{t}.pcm"));
        fs::write(&path, buf)?;
        paths.push(path);
    }
    Ok(paths)
}

#[implement(DDiscFormat2RawCDEvents)]
struct Sink {
    log: Mutex<fs::File>,
    t0: Instant,
    burn_thread: std::thread::ThreadId,
    vtable: AtomicU32,
    invoke: AtomicU32,
    last_action: AtomicU32,
}

impl Sink_Impl {
    fn record(&self, path: &str, progress: Option<&IDispatch>) {
        let line = match progress.map(|p| p.cast::<IDiscFormat2RawCDEventArgs>()) {
            Some(Ok(a)) => unsafe {
                let action = a.CurrentAction().map(|x| x.0).unwrap_or(-1);
                let prev = self.last_action.swap(action as u32, Ordering::SeqCst);
                if prev != action as u32 {
                    println!("--- action {} ---", action_name(action));
                }
                format!(
                    "{:.3},{},{},{},{},{},{},{},{},{},{},{},{}",
                    self.t0.elapsed().as_secs_f64(),
                    path,
                    std::thread::current().id() == self.burn_thread,
                    action_name(action),
                    a.ElapsedTime().unwrap_or(-1),
                    a.RemainingTime().unwrap_or(-1),
                    a.StartLba().unwrap_or(i32::MIN),
                    a.SectorCount().unwrap_or(-1),
                    a.LastReadLba().unwrap_or(i32::MIN),
                    a.LastWrittenLba().unwrap_or(i32::MIN),
                    a.TotalSystemBuffer().unwrap_or(-1),
                    a.UsedSystemBuffer().unwrap_or(-1),
                    a.FreeSystemBuffer().unwrap_or(-1),
                )
            },
            Some(Err(e)) => format!("{:.3},{},cast failed {}", self.t0.elapsed().as_secs_f64(), path, err(&e)),
            None => format!("{:.3},{},no progress object", self.t0.elapsed().as_secs_f64(), path),
        };
        println!("{line}");
        let _ = writeln!(self.log.lock().unwrap(), "{line}");
    }
}

fn action_name(a: i32) -> &'static str {
    match a {
        0 => "UNKNOWN",
        1 => "PREPARING",
        2 => "WRITING",
        3 => "FINISHING",
        _ => "other",
    }
}

impl DDiscFormat2RawCDEvents_Impl for Sink_Impl {
    fn Update(&self, _object: Ref<IDispatch>, progress: Ref<IDispatch>) -> Result<()> {
        self.vtable.fetch_add(1, Ordering::SeqCst);
        self.record("vtable", progress.as_ref());
        Ok(())
    }
}

impl IDispatch_Impl for Sink_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }
    fn GetIDsOfNames(&self, _: *const GUID, _: *const PCWSTR, _: u32, _: u32, _: *mut i32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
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
    ) -> Result<()> {
        self.invoke.fetch_add(1, Ordering::SeqCst);
        unsafe {
            if dispid as u32 == DISPID_DDISCFORMAT2RAWCDEVENTS_UPDATE && !params.is_null() && (*params).cArgs >= 2 {
                // Arguments arrive in reverse: rgvarg[0] is `progress`, rgvarg[1] is `object`.
                let progress = vdispatch(&*(*params).rgvarg);
                self.record("invoke", progress.as_ref());
            } else {
                println!("Invoke with unexpected dispid {dispid}");
            }
        }
        Ok(())
    }
}

fn burn(index: i32, gaps: bool) -> Result<()> {
    let dir = std::env::temp_dir().join("imapi2-probe");
    let paths = write_tracks(&dir).expect("writing test tracks");
    println!("tracks in {}", dir.display());
    unsafe {
        let master: IDiscMaster2 = CoCreateInstance(&MsftDiscMaster2, None, CLSCTX_ALL)?;
        let (id, rec) = recorder(&master, index)?;
        println!("drive {index}: {id} {} {}", rec.VendorId()?, rec.ProductId()?);

        let writer: IDiscFormat2RawCD = CoCreateInstance(&MsftDiscFormat2RawCD, None, CLSCTX_ALL)?;
        show!("IsRecorderSupported", writer.IsRecorderSupported(&rec).map(yes));
        show!("IsCurrentMediaSupported", writer.IsCurrentMediaSupported(&rec).map(yes));
        writer.SetRecorder(&rec)?;
        writer.SetClientName(&BSTR::from("burnarr-probe"))?;

        let t = Instant::now();
        writer.PrepareMedia()?;
        println!("PrepareMedia took {:.2}s", t.elapsed().as_secs_f64());
        let result = burn_prepared(&writer, &paths, gaps, &dir);
        show!("ReleaseMedia", writer.ReleaseMedia().map(|_| "ok"));
        result
    }
}

unsafe fn burn_prepared(writer: &IDiscFormat2RawCD, paths: &[PathBuf], gaps: bool, dir: &Path) -> Result<()> {
    unsafe {
        let leadout_limit = writer.LastPossibleStartOfLeadout()?;
        println!("LastPossibleStartOfLeadout {leadout_limit} ({:.2} min)", leadout_limit as f64 / 75.0 / 60.0);
        let supported: Vec<i32> = variants(writer.SupportedSectorTypes()?)?
            .iter()
            .map(|v| VariantToInt32(v).unwrap_or(-1))
            .collect();
        println!(
            "SupportedSectorTypes (prepared) {:?}",
            supported.iter().map(|t| sector_type(*t)).collect::<Vec<_>>()
        );
        let chosen = if supported.contains(&2) { 2 } else { 1 };
        println!("using sector type {}", sector_type(chosen));

        let creator: IRawCDImageCreator = CoCreateInstance(&MsftRawCDImageCreator, None, CLSCTX_ALL)?;
        creator.SetResultingImageType(IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE(chosen))?;
        creator.SetDisableGaplessAudio(if gaps { VARIANT_TRUE } else { VARIANT_FALSE })?;
        println!("DisableGaplessAudio {}", yes(creator.DisableGaplessAudio()?));
        for p in paths {
            let stream = SHCreateStreamOnFileEx(
                &HSTRING::from(p.as_os_str()),
                0x20, // STGM_READ | STGM_SHARE_DENY_WRITE
                0x80, // FILE_ATTRIBUTE_NORMAL
                false,
                None,
            )?;
            let track = creator.AddTrack(IMAPI_CD_SECTOR_AUDIO, &stream)?;
            println!("AddTrack {} -> track {track}", p.display());
        }
        let image = creator.CreateResultImage()?;
        let leadout = creator.StartOfLeadout()?;
        println!("creator StartOfLeadout {leadout}; fits: {}", leadout <= leadout_limit);
        show!("ExpectedTableOfContents", list(creator.ExpectedTableOfContents(), |v| vtext(v)));
        let mut stat: STATSTG = core::mem::zeroed();
        image.Stat(&mut stat, STATFLAG_NONAME)?;
        println!(
            "image stream {} bytes = {} sectors of {}",
            stat.cbSize,
            stat.cbSize / if chosen == 2 { 2448 } else { 2368 },
            if chosen == 2 { 2448 } else { 2368 }
        );

        writer.SetRequestedSectorType(IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE(chosen))?;
        writer.SetWriteSpeed(-1, VARIANT_FALSE)?;
        show!("CurrentWriteSpeed", writer.CurrentWriteSpeed());

        let log_path = dir.join("progress.csv");
        let mut log = fs::File::create(&log_path).expect("progress.csv");
        writeln!(
            log,
            "t,path,on_burn_thread,action,elapsed,remaining,start_lba,sector_count,last_read_lba,last_written_lba,total_buf,used_buf,free_buf"
        )
        .unwrap();
        let t0 = Instant::now();
        let sink: DDiscFormat2RawCDEvents = Sink {
            log: Mutex::new(log),
            t0,
            burn_thread: std::thread::current().id(),
            vtable: AtomicU32::new(0),
            invoke: AtomicU32::new(0),
            last_action: AtomicU32::new(u32::MAX),
        }
        .into();
        let cpc: IConnectionPointContainer = writer.cast()?;
        let cp = cpc.FindConnectionPoint(&DDiscFormat2RawCDEvents::IID)?;
        let cookie = cp.Advise(&sink)?;

        println!("WriteMedia...");
        let result = writer.WriteMedia(&image);
        println!(
            "WriteMedia returned after {:.1}s: {}",
            t0.elapsed().as_secs_f64(),
            match &result {
                Ok(()) => "ok".to_string(),
                Err(e) => err(e),
            }
        );
        let _ = cp.Unadvise(cookie);
        let s = sink.as_impl();
        println!(
            "events via vtable Update: {}, via IDispatch::Invoke: {}",
            s.vtable.load(Ordering::SeqCst),
            s.invoke.load(Ordering::SeqCst)
        );
        println!("progress log: {}", log_path.display());
        result
    }
}
