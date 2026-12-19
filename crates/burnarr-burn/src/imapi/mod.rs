//! Real drives through IMAPI2 (Windows only): the drive list, each drive's
//! status, capacity, write speeds and eject, and writing (`write.rs`).
//!
//! Every IMAPI2 call but a write runs on [`ComThread::shared`]; a write
//! gets a COM thread of its own. A drive keeps only its IMAPI2 id and builds
//! the COM objects it needs on the thread each time, so nothing COM crosses
//! threads. The probe on `probe/imapi2-real-drive` (#13) established the
//! calls and the values they return.

mod com;
mod status;
mod toc;
mod write;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;

use burnarr_project::DiscLayout;
use windows::Win32::Foundation::{E_FAIL, VARIANT_BOOL};
use windows::Win32::Storage::Imapi::{
    IDiscFormat2RawCD, IDiscMaster2, IDiscRecorder2, MsftDiscFormat2RawCD, MsftDiscMaster2,
    MsftDiscRecorder2,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, SAFEARRAY};
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayGetVartype,
};
use windows::Win32::System::Variant::{
    VARIANT, VT_VARIANT, VariantClear, VariantToInt32, VariantToStringAlloc,
};
use windows::core::BSTR;

pub use com::ComThread;
pub use status::{Hresult, Readings, Subcode};
use status::{
    cd_text_subcode, disc_status, display_name, drive_error, drive_letter, is_disconnected,
};
pub use toc::{Toc, TocEntry, read_toc};

use crate::RawProgress;
use crate::cd_text::CdText;
use crate::drive::{
    Cancel, DiscState, DiscStatus, Drive, DriveError, DriveInfo, DriveList, WriteFailure,
};
use crate::setup::WriteSpeed;

/// The name IMAPI2 shows as the drive's `ExclusiveAccessOwner` while
/// burnarr holds it.
pub const CLIENT_NAME: &str = "Burnarr";

/// Every drive Windows can burn with, through IMAPI2. A drive without a
/// drive letter is left out: the Burn dialog names drives by letter.
pub struct ImapiDrives;

impl ImapiDrives {
    /// The drives as IMAPI2 drives, for reading their raw
    /// [`ImapiDrive::readings`].
    pub fn all(&self) -> Vec<ImapiDrive> {
        ComThread::shared()
            .run(list)
            .into_iter()
            .map(|info| ImapiDrive { info })
            .collect()
    }
}

impl DriveList for ImapiDrives {
    fn drives(&self) -> Vec<Arc<dyn Drive>> {
        self.all()
            .into_iter()
            .map(|drive| Arc::new(drive) as Arc<dyn Drive>)
            .collect()
    }
}

/// One drive, by its IMAPI2 recorder id.
pub struct ImapiDrive {
    info: DriveInfo,
}

impl ImapiDrive {
    /// What IMAPI2 says about the drive and its disc right now, before
    /// it's mapped to a [`DiscStatus`]. For the `disc-info` example.
    pub fn readings(&self) -> Readings {
        let id = self.info.id.clone();
        ComThread::shared().run(move || readings(&id))
    }

    /// The subcode the drive takes for raw disc-at-once. Asked on a COM
    /// thread of its own, so a drive that's slow to answer never holds up
    /// the status polls on [`ComThread::shared`].
    pub fn subcodes(&self) -> Result<Vec<Subcode>, Hresult> {
        let id = self.info.id.clone();
        ComThread::spawn("burnarr subcode")
            .map_err(|_| E_FAIL.0 as u32)?
            .run(move || {
                recorder(&id)
                    .and_then(|recorder| raw_writer(&recorder))
                    .and_then(|writer| subcodes(&writer))
                    .map_err(|e| hresult(&e))
            })
    }

    /// Runs `job` with the drive's recorder on the COM thread.
    fn on_com<R: Send + 'static>(
        &self,
        job: impl FnOnce(&IDiscRecorder2) -> Result<R, DriveError> + Send + 'static,
    ) -> Result<R, DriveError> {
        let id = self.info.id.clone();
        ComThread::shared().run(move || {
            let recorder = recorder(&id).map_err(|e| failed(&e, None))?;
            job(&recorder)
        })
    }
}

impl Drive for ImapiDrive {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn is_connected(&self) -> bool {
        !is_disconnected(&self.readings())
    }

    fn status(&self) -> DiscStatus {
        disc_status(&self.readings())
    }

    /// `PrepareMedia` → `LastPossibleStartOfLeadout` → `ReleaseMedia`.
    fn free_sectors(&self) -> Result<u64, DriveError> {
        self.on_com(|recorder| {
            let fail = |e: windows::core::Error| failed(&e, Some(recorder));
            let writer = raw_writer(recorder).map_err(fail)?;
            unsafe {
                writer
                    .SetClientName(&BSTR::from(CLIENT_NAME))
                    .map_err(fail)?;
                writer.PrepareMedia().map_err(fail)?;
                let leadout = writer.LastPossibleStartOfLeadout();
                let _ = writer.ReleaseMedia();
                Ok(u64::try_from(leadout.map_err(fail)?).unwrap_or(0))
            }
        })
    }

    fn write_speeds(&self) -> Vec<u32> {
        self.on_com(|recorder| {
            let writer = raw_writer(recorder).map_err(|e| failed(&e, None))?;
            let speeds = unsafe { writer.SupportedWriteSpeeds() }.map_err(|e| failed(&e, None))?;
            let speeds = unsafe { variants(speeds, |v| VariantToInt32(v).ok()) };
            Ok(speeds
                .into_iter()
                .flatten()
                .filter_map(|s| u32::try_from(s).ok())
                .filter(|&s| s > 0)
                .collect())
        })
        .unwrap_or_default()
    }

    fn takes_cd_text(&self) -> Option<bool> {
        let subcodes = self.subcodes().ok().filter(|s| !s.is_empty())?;
        Some(cd_text_subcode(&subcodes).is_some())
    }

    /// Writes on a COM thread of its own, so a write that takes minutes
    /// never holds up status polls on [`ComThread::shared`]. Progress comes
    /// back to this thread as the write goes.
    fn write(
        &self,
        layout: &DiscLayout,
        track_files: &[PathBuf],
        speed: WriteSpeed,
        cd_text: Option<&CdText>,
        on_progress: &mut dyn FnMut(RawProgress),
        cancel: &Cancel,
    ) -> Result<(), WriteFailure> {
        let thread = ComThread::spawn("burnarr write").map_err(|_| WriteFailure {
            disc: DiscState::Untouched,
            error: DriveError::Unknown(E_FAIL.0 as u32),
        })?;
        let (tx, rx) = channel();
        let (result_tx, result_rx) = channel();
        let (id, layout, files) = (self.info.id.clone(), layout.clone(), track_files.to_vec());
        let (cd_text, cancel) = (cd_text.cloned(), cancel.clone());
        thread.send(move || {
            let disc = write::Disc {
                layout: &layout,
                files: &files,
                cd_text: cd_text.as_ref(),
            };
            let result = write::write_disc(&id, disc, speed, tx, cancel);
            let _ = result_tx.send(result);
        });
        // The channel closes when the write is over and its sink is gone.
        for progress in rx {
            on_progress(progress);
        }
        // No answer means the write panicked partway: assume the worst.
        result_rx.recv().unwrap_or(Err(WriteFailure {
            disc: DiscState::Ruined,
            error: DriveError::Unknown(E_FAIL.0 as u32),
        }))
    }

    fn eject(&self) -> Result<(), DriveError> {
        self.on_com(|recorder| {
            unsafe { recorder.EjectMedia() }.map_err(|e| failed(&e, Some(recorder)))
        })
    }
}

fn hresult(e: &windows::core::Error) -> Hresult {
    e.code().0 as u32
}

/// A failed call as a [`DriveError`], naming the app that holds the drive
/// when that's why.
fn failed(e: &windows::core::Error, recorder: Option<&IDiscRecorder2>) -> DriveError {
    drive_error(hresult(e), recorder.and_then(owner))
}

/// The app holding the drive, as IMAPI2 names it.
fn owner(recorder: &IDiscRecorder2) -> Option<String> {
    unsafe { recorder.ExclusiveAccessOwner() }
        .ok()
        .map(|o| o.to_string())
}

fn recorder(id: &str) -> windows::core::Result<IDiscRecorder2> {
    unsafe {
        let recorder: IDiscRecorder2 = CoCreateInstance(&MsftDiscRecorder2, None, CLSCTX_ALL)?;
        recorder.InitializeDiscRecorder(&BSTR::from(id))?;
        Ok(recorder)
    }
}

fn raw_writer(recorder: &IDiscRecorder2) -> windows::core::Result<IDiscFormat2RawCD> {
    unsafe {
        let writer: IDiscFormat2RawCD = CoCreateInstance(&MsftDiscFormat2RawCD, None, CLSCTX_ALL)?;
        writer.SetRecorder(recorder)?;
        Ok(writer)
    }
}

/// `SupportedSectorTypes`: the subcode `writer`'s drive takes.
fn subcodes(writer: &IDiscFormat2RawCD) -> windows::core::Result<Vec<Subcode>> {
    let types = unsafe { variants(writer.SupportedSectorTypes()?, |v| VariantToInt32(v).ok()) };
    Ok(types
        .into_iter()
        .flatten()
        .filter_map(Subcode::from_sector_type)
        .collect())
}

fn yes(b: VARIANT_BOOL) -> bool {
    b.0 != 0
}

/// Every drive with a letter, in IMAPI2's order. No IMAPI2 at all (a
/// stopped service, a stripped-down Windows) is no drives.
fn list() -> Vec<DriveInfo> {
    let Ok(master) =
        (unsafe { CoCreateInstance::<_, IDiscMaster2>(&MsftDiscMaster2, None, CLSCTX_ALL) })
    else {
        return Vec::new();
    };
    let count = unsafe { master.Count() }.unwrap_or(0);
    (0..count)
        .filter_map(|ix| {
            let id = unsafe { master.get_Item(ix) }.ok()?.to_string();
            let recorder = recorder(&id).ok()?;
            let paths = unsafe { recorder.VolumePathNames() }.ok()?;
            let paths: Vec<String> = unsafe { variants(paths, |v| text(v)) }
                .into_iter()
                .flatten()
                .collect();
            let letter = drive_letter(&paths)?;
            let vendor = unsafe { recorder.VendorId() }.unwrap_or_default();
            let product = unsafe { recorder.ProductId() }.unwrap_or_default();
            Some(DriveInfo {
                id,
                letter,
                name: display_name(&vendor.to_string(), &product.to_string()),
            })
        })
        .collect()
}

fn readings(id: &str) -> Readings {
    let recorder = match recorder(id) {
        Ok(r) => r,
        Err(e) => return all_failed(hresult(&e)),
    };
    let exclusive_owner = unsafe { recorder.ExclusiveAccessOwner() }
        .map(|o| o.to_string())
        .map_err(|e| hresult(&e));
    let writer: IDiscFormat2RawCD =
        match unsafe { CoCreateInstance(&MsftDiscFormat2RawCD, None, CLSCTX_ALL) } {
            Ok(w) => w,
            Err(e) => return all_failed(hresult(&e)),
        };
    let recorder_supported = unsafe { writer.IsRecorderSupported(&recorder) }
        .map(yes)
        .map_err(|e| hresult(&e));
    let (media_type, physically_blank) = match unsafe { writer.SetRecorder(&recorder) } {
        Ok(()) => unsafe {
            (
                writer
                    .CurrentPhysicalMediaType()
                    .map(|t| t.0)
                    .map_err(|e| hresult(&e)),
                writer
                    .MediaPhysicallyBlank()
                    .map(yes)
                    .map_err(|e| hresult(&e)),
            )
        },
        Err(e) => (Err(hresult(&e)), Err(hresult(&e))),
    };
    Readings {
        exclusive_owner,
        recorder_supported,
        media_type,
        physically_blank,
    }
}

fn all_failed(hr: Hresult) -> Readings {
    Readings {
        exclusive_owner: Err(hr),
        recorder_supported: Err(hr),
        media_type: Err(hr),
        physically_blank: Err(hr),
    }
}

/// Reads each element of a one-dimensional SAFEARRAY of VARIANTs, then
/// frees the array. An array of anything else reads as empty.
///
/// # Safety
/// `array` must be a SAFEARRAY IMAPI2 just returned, owned by the caller.
unsafe fn variants<T>(array: *mut SAFEARRAY, read: impl Fn(&VARIANT) -> T) -> Vec<T> {
    if array.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    unsafe {
        if SafeArrayGetVartype(array) == Ok(VT_VARIANT)
            && let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1))
        {
            for ix in lo..=hi {
                let mut v = VARIANT::default();
                if SafeArrayGetElement(array, &ix, &mut v as *mut VARIANT as *mut _).is_ok() {
                    out.push(read(&v));
                    let _ = VariantClear(&mut v);
                }
            }
        }
        let _ = SafeArrayDestroy(array);
    }
    out
}

/// A VARIANT as text, if it can be.
///
/// # Safety
/// `v` must be a valid, initialised VARIANT.
unsafe fn text(v: &VARIANT) -> Option<String> {
    unsafe {
        let p = VariantToStringAlloc(v).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing_drive() -> ImapiDrive {
        ImapiDrive {
            info: DriveInfo {
                id: r"\\?\no-such-recorder".into(),
                letter: "Z:".into(),
                name: "Nowhere".into(),
            },
        }
    }

    #[test]
    fn every_listed_drive_has_a_letter_and_a_name() {
        // This machine has no optical drive, so the list is empty here; with
        // one, each must come back named and lettered.
        for drive in ImapiDrives.drives() {
            let info = drive.info();
            assert!(info.letter.ends_with(':'), "{info:?}");
            assert!(!info.name.is_empty(), "{info:?}");
        }
    }

    #[test]
    fn a_drive_that_isnt_there_is_never_ready() {
        let drive = missing_drive();
        assert!(!drive.status().is_ready());
        assert!(drive.free_sectors().is_err());
        assert!(drive.write_speeds().is_empty());
        assert!(drive.eject().is_err());
        assert_eq!(drive.takes_cd_text(), None);
    }

    #[test]
    fn writing_to_a_drive_that_isnt_there_leaves_the_disc_untouched() {
        let layout = burnarr_project::layout(&burnarr_project::Project::new());
        let mut events = 0;
        let failure = missing_drive()
            .write(
                &layout,
                &[],
                WriteSpeed::Max,
                None,
                &mut |_| events += 1,
                &Cancel::default(),
            )
            .unwrap_err();
        assert_eq!(failure.disc, DiscState::Untouched);
        assert_eq!(events, 0);
    }
}
