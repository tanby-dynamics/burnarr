//! Turning what IMAPI2 says about a drive into burnarr's terms. Pure: it
//! takes plain values and HRESULTs, so every rule is tested without a drive.

use windows::Win32::Storage::Imapi::{
    IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE, IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED,
    IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW, IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY,
};

use crate::drive::{BusyReason, DiscState, DiscStatus, DriveError, Unsupported, WriteFailure};

/// An HRESULT, as the `u32` Windows prints it in (`0xC0AA0607`).
pub type Hresult = u32;

// IMAPI2's own errors (imapi2error.h). The `windows` crate files these under
// `Win32::System::AddressBook`, so they're spelled out here.
pub const E_IMAPI_RECORDER_MEDIA_NO_MEDIA: Hresult = 0xC0AA_0202;
pub const E_IMAPI_RECORDER_MEDIA_INCOMPATIBLE: Hresult = 0xC0AA_0203;
pub const E_IMAPI_RECORDER_MEDIA_UPSIDE_DOWN: Hresult = 0xC0AA_0204;
pub const E_IMAPI_RECORDER_MEDIA_BECOMING_READY: Hresult = 0xC0AA_0205;
pub const E_IMAPI_RECORDER_MEDIA_FORMAT_IN_PROGRESS: Hresult = 0xC0AA_0206;
/// The drive is busy with a long job, such as finishing a write. The probe
/// (#13) saw it from `IsRecorderSupported` after a killed burn.
pub const E_IMAPI_RECORDER_MEDIA_BUSY: Hresult = 0xC0AA_0207;
pub const E_IMAPI_RECORDER_MEDIA_WRITE_PROTECTED: Hresult = 0xC0AA_0209;
/// Another app holds the drive for exclusive access.
pub const E_IMAPI_RECORDER_LOCKED: Hresult = 0xC0AA_0210;
pub const E_IMAPI_LOSS_OF_STREAMING: Hresult = 0xC0AA_0300;
/// The older IMAPI spelling of a buffer underrun.
pub const IMAPI_E_LOSS_OF_STREAMING: Hresult = 0x8004_0227;
/// What `WriteMedia` may fail with after `CancelWrite`.
pub const E_IMAPI_REQUEST_CANCELLED: Hresult = 0xC0AA_0002;
/// The drive can't write raw disc-at-once.
pub const E_IMAPI_DF2RAW_RECORDER_NOT_SUPPORTED: Hresult = 0xC0AA_0610;

/// The drive failed partway through writing: a bad disc, a speed the disc
/// can't take, or a drive that stopped answering properly.
const WRITE_ERRORS: [Hresult; 5] = [
    0x8004_022C, // IMAPI_E_CANNOT_WRITE_TO_MEDIA
    0xC0AA_0301, // E_IMAPI_UNEXPECTED_RESPONSE_FROM_DEVICE
    0xC0AA_02FF, // E_IMAPI_RECORDER_INVALID_RESPONSE_FROM_DEVICE
    0xC0AA_020D, // E_IMAPI_RECORDER_COMMAND_TIMEOUT
    0xC0AA_020F, // E_IMAPI_RECORDER_MEDIA_SPEED_MISMATCH
];
pub const E_IMAPI_DF2RAW_WRITE_IN_PROGRESS: Hresult = 0xC0AA_0600;
pub const E_IMAPI_DF2RAW_MEDIA_IS_NOT_BLANK: Hresult = 0xC0AA_0606;
/// "Only blank CD-R/RW media is supported": what `IsRecorderSupported`
/// errors with for a disc that isn't blank (the probe, #13).
pub const E_IMAPI_DF2RAW_MEDIA_IS_NOT_SUPPORTED: Hresult = 0xC0AA_0607;
/// `HRESULT_FROM_WIN32(ERROR_DEV_NOT_EXIST)`.
pub const E_DEV_NOT_EXIST: Hresult = 0x8007_0037;
/// `HRESULT_FROM_WIN32(ERROR_NO_SUCH_DEVICE)`.
pub const E_NO_SUCH_DEVICE: Hresult = 0x8007_01B1;
/// `HRESULT_FROM_WIN32(ERROR_DEVICE_NOT_CONNECTED)`.
pub const E_DEVICE_NOT_CONNECTED: Hresult = 0x8007_048F;

// IMAPI_MEDIA_PHYSICAL_TYPE values.
pub const MEDIA_UNKNOWN: i32 = 0;
pub const MEDIA_CDROM: i32 = 1;
pub const MEDIA_CDR: i32 = 2;
pub const MEDIA_CDRW: i32 = 3;

/// The subcode a drive takes with each sector of raw disc-at-once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subcode {
    /// P and Q only, 16 bytes: no room for CD-Text.
    PqOnly,
    /// P to W, 96 bytes, R to W "corrected and de-interleaved".
    Cooked,
    /// P to W, 96 bytes, as they go on the disc.
    Raw,
}

impl Subcode {
    /// What IMAPI2 calls it.
    pub fn sector_type(self) -> IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE {
        match self {
            Subcode::PqOnly => IMAPI_FORMAT2_RAW_CD_SUBCODE_PQ_ONLY,
            Subcode::Cooked => IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED,
            Subcode::Raw => IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_RAW,
        }
    }

    /// The subcode of an `IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE` value.
    pub fn from_sector_type(value: i32) -> Option<Self> {
        [Subcode::PqOnly, Subcode::Cooked, Subcode::Raw]
            .into_iter()
            .find(|subcode| subcode.sector_type().0 == value)
    }
}

/// The subcode for a burn without CD-Text: cooked when the drive takes it
/// (as the probed drive did), else P and Q only.
pub fn plain_subcode(taken: &[Subcode]) -> Subcode {
    if taken.contains(&Subcode::Cooked) {
        Subcode::Cooked
    } else {
        Subcode::PqOnly
    }
}

/// The subcode for a burn with CD-Text, or `None` for a drive that takes
/// only P and Q: raw first, then cooked.
///
/// CD-Text packs aren't interleaved in the lead-in and carry a CRC in place
/// of R-W's parity, so they must reach the disc as they are. Raw is the form
/// that promises that: cdrdao's raw driver (GenericMMCraw.cc) writes CD-Text
/// in no other, and cooked means the drive may interleave and add parity.
/// That cooked spoils it on a real drive isn't proven (cdrecord's man page
/// only calls that form less preferred), so it's still tried when it's all
/// there is.
pub fn cd_text_subcode(taken: &[Subcode]) -> Option<Subcode> {
    [Subcode::Raw, Subcode::Cooked]
        .into_iter()
        .find(|subcode| taken.contains(subcode))
}

/// What a status read got from IMAPI2, each property as its value or the
/// HRESULT it failed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readings {
    /// `IDiscRecorder2::ExclusiveAccessOwner`: the app holding the drive,
    /// empty when none does.
    pub exclusive_owner: Result<String, Hresult>,
    /// `IDiscFormat2RawCD::IsRecorderSupported`: can the drive burn
    /// disc-at-once?
    pub recorder_supported: Result<bool, Hresult>,
    /// `IDiscFormat2RawCD::CurrentPhysicalMediaType`.
    pub media_type: Result<i32, Hresult>,
    /// `IDiscFormat2RawCD::MediaPhysicallyBlank`.
    pub physically_blank: Result<bool, Hresult>,
}

impl Readings {
    fn errors(&self) -> impl Iterator<Item = Hresult> {
        [
            self.exclusive_owner.as_ref().err().copied(),
            self.recorder_supported.err(),
            self.media_type.err(),
            self.physically_blank.err(),
        ]
        .into_iter()
        .flatten()
    }

    fn any_error(&self, codes: &[Hresult]) -> bool {
        self.errors().any(|e| codes.contains(&e))
    }

    /// The owner's name, when another app holds the drive and says who.
    fn owner(&self) -> Option<String> {
        named(self.exclusive_owner.as_ref().ok().cloned())
    }
}

fn named(owner: Option<String>) -> Option<String> {
    owner.map(|o| o.trim().to_owned()).filter(|o| !o.is_empty())
}

const FINISHING: [Hresult; 4] = [
    E_IMAPI_RECORDER_MEDIA_BUSY,
    E_IMAPI_RECORDER_MEDIA_FORMAT_IN_PROGRESS,
    E_IMAPI_DF2RAW_WRITE_IN_PROGRESS,
    // Seen while a disc spins up; the next poll reads it properly.
    E_IMAPI_RECORDER_MEDIA_BECOMING_READY,
];

/// The disc status the Burn dialog shows for these readings. In order: who
/// holds the drive, whether it's busy, whether it can burn audio at all,
/// then what's in the tray. Only a blank CD-R or CD-RW that every reading
/// agrees on is ready.
pub fn disc_status(r: &Readings) -> DiscStatus {
    if let Some(owner) = r.owner() {
        return DiscStatus::Busy(BusyReason::InUseBy(Some(owner)));
    }
    if r.any_error(&[E_IMAPI_RECORDER_LOCKED]) {
        return DiscStatus::Busy(BusyReason::InUseBy(None));
    }
    if r.any_error(&FINISHING) {
        return DiscStatus::Busy(BusyReason::Finishing);
    }
    // Only a successful FALSE: IsRecorderSupported *errors* for a disc that
    // isn't blank or a busy drive.
    if r.recorder_supported == Ok(false) {
        return DiscStatus::NotSupported(Unsupported::Drive);
    }
    if r.any_error(&[E_IMAPI_RECORDER_MEDIA_NO_MEDIA]) || r.media_type == Ok(MEDIA_UNKNOWN) {
        return DiscStatus::NoDisc;
    }
    if r.any_error(&[E_IMAPI_RECORDER_MEDIA_UPSIDE_DOWN]) {
        return DiscStatus::NotSupported(Unsupported::UpsideDown);
    }
    if r.any_error(&[E_IMAPI_RECORDER_MEDIA_WRITE_PROTECTED]) {
        return DiscStatus::NotSupported(Unsupported::WriteProtected);
    }
    // A DVD or BD errors the same "only blank CD-R/RW" way as a used CD, so
    // the disc's type comes first.
    let not_a_cd =
        matches!(r.media_type, Ok(t) if !matches!(t, MEDIA_CDROM | MEDIA_CDR | MEDIA_CDRW));
    if not_a_cd || r.any_error(&[E_IMAPI_RECORDER_MEDIA_INCOMPATIBLE]) {
        return DiscStatus::NotSupported(Unsupported::Disc);
    }
    if r.physically_blank == Ok(false)
        || r.media_type == Ok(MEDIA_CDROM)
        || r.any_error(&[
            E_IMAPI_DF2RAW_MEDIA_IS_NOT_SUPPORTED,
            E_IMAPI_DF2RAW_MEDIA_IS_NOT_BLANK,
        ])
    {
        return DiscStatus::NotBlank;
    }
    match (r.recorder_supported, r.media_type, r.physically_blank) {
        (Ok(true), Ok(t @ (MEDIA_CDR | MEDIA_CDRW)), Ok(true)) => DiscStatus::Ready {
            rewritable: t == MEDIA_CDRW,
        },
        // Something IMAPI2 couldn't say: never call it ready.
        _ => DiscStatus::NotSupported(Unsupported::Disc),
    }
}

/// The HRESULTs of a drive that's no longer there: unplugged, or gone from
/// the system since it was listed.
const DISCONNECTED: [Hresult; 3] = [E_DEV_NOT_EXIST, E_NO_SUCH_DEVICE, E_DEVICE_NOT_CONNECTED];

/// Whether these readings come from a drive that has vanished.
pub fn is_disconnected(r: &Readings) -> bool {
    r.any_error(&DISCONNECTED)
}

/// What a failed IMAPI2 call means for burning. `owner` is the drive's
/// `ExclusiveAccessOwner`, when it was read.
pub fn drive_error(hr: Hresult, owner: Option<String>) -> DriveError {
    match hr {
        E_IMAPI_RECORDER_MEDIA_NO_MEDIA => DriveError::NoDisc,
        E_IMAPI_DF2RAW_MEDIA_IS_NOT_BLANK | E_IMAPI_DF2RAW_MEDIA_IS_NOT_SUPPORTED => {
            DriveError::NotBlank
        }
        E_IMAPI_RECORDER_MEDIA_INCOMPATIBLE => DriveError::UnsupportedDisc,
        E_IMAPI_RECORDER_MEDIA_UPSIDE_DOWN => DriveError::UpsideDown,
        E_IMAPI_RECORDER_MEDIA_WRITE_PROTECTED => DriveError::WriteProtected,
        E_IMAPI_RECORDER_LOCKED => DriveError::InUseBy(named(owner)),
        h if FINISHING.contains(&h) => DriveError::Busy,
        E_IMAPI_LOSS_OF_STREAMING | IMAPI_E_LOSS_OF_STREAMING => DriveError::Underrun,
        E_IMAPI_REQUEST_CANCELLED => DriveError::Cancelled,
        E_IMAPI_DF2RAW_RECORDER_NOT_SUPPORTED => DriveError::CantBurnAudio,
        h if WRITE_ERRORS.contains(&h) => DriveError::WriteError,
        h if DISCONNECTED.contains(&h) => DriveError::Disconnected,
        other => DriveError::Unknown(other),
    }
}

/// How far a write got when it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    /// `WriteMedia` hadn't been called: nothing reached the disc.
    NotStarted,
    /// `WriteMedia` was running.
    Started,
    /// `WriteMedia` was running and burnarr called `CancelWrite`.
    Cancelled,
}

/// A failed write, from the HRESULT it failed with. Whether the disc is
/// ruined depends only on whether `WriteMedia` had started (spec §4,
/// Failed); a cancelled write is cancelled whatever code the drive gives.
pub fn write_failure(hr: Hresult, owner: Option<String>, writing: Writing) -> WriteFailure {
    match writing {
        Writing::NotStarted => WriteFailure {
            disc: DiscState::Untouched,
            error: drive_error(hr, owner),
        },
        Writing::Started => WriteFailure {
            disc: DiscState::Ruined,
            error: drive_error(hr, owner),
        },
        Writing::Cancelled => WriteFailure {
            disc: DiscState::Ruined,
            error: DriveError::Cancelled,
        },
    }
}

/// The drive's name from its vendor and product ids, which IMAPI2 pads
/// with spaces: "MATSHITA UJ240AS".
pub fn display_name(vendor: &str, product: &str) -> String {
    let name = [vendor.trim(), product.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        "CD drive".to_owned()
    } else {
        name
    }
}

/// The drive letter, with its colon, from `VolumePathNames` ("H:\"). A
/// drive mounted only in a folder has none.
pub fn drive_letter(paths: &[String]) -> Option<String> {
    paths.iter().find_map(|p| {
        let mut chars = p.chars();
        match (chars.next(), chars.next(), chars.as_str()) {
            (Some(l), Some(':'), "\\" | "") if l.is_ascii_alphabetic() => {
                Some(format!("{}:", l.to_ascii_uppercase()))
            }
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The readings of the probe's blank 80-minute CD-R
    /// (`logs/status-blank-cdr.txt` on `probe/imapi2-real-drive`).
    fn blank_cdr() -> Readings {
        Readings {
            exclusive_owner: Ok(String::new()),
            recorder_supported: Ok(true),
            media_type: Ok(MEDIA_CDR),
            physically_blank: Ok(true),
        }
    }

    #[test]
    fn each_sector_type_reads_back_as_its_subcode() {
        // The values in the SDK's imapi2.idl.
        for (value, subcode) in [
            (1, Subcode::PqOnly),
            (2, Subcode::Cooked),
            (3, Subcode::Raw),
        ] {
            assert_eq!(Subcode::from_sector_type(value), Some(subcode));
            assert_eq!(subcode.sector_type().0, value);
        }
        assert_eq!(Subcode::from_sector_type(0), None);
        assert_eq!(Subcode::from_sector_type(4), None);
    }

    #[test]
    fn a_burn_without_cd_text_takes_cooked_subcode_else_p_and_q() {
        use Subcode::{Cooked, PqOnly, Raw};
        assert_eq!(plain_subcode(&[PqOnly, Cooked, Raw]), Cooked);
        assert_eq!(plain_subcode(&[PqOnly, Raw]), PqOnly);
        assert_eq!(plain_subcode(&[]), PqOnly);
    }

    #[test]
    fn cd_text_takes_raw_subcode_then_cooked_and_never_p_and_q_only() {
        use Subcode::{Cooked, PqOnly, Raw};
        assert_eq!(cd_text_subcode(&[PqOnly, Cooked, Raw]), Some(Raw));
        assert_eq!(cd_text_subcode(&[PqOnly, Cooked]), Some(Cooked));
        assert_eq!(cd_text_subcode(&[PqOnly]), None);
        assert_eq!(cd_text_subcode(&[]), None);
    }

    #[test]
    fn a_blank_cdr_is_ready() {
        assert_eq!(
            disc_status(&blank_cdr()),
            DiscStatus::Ready { rewritable: false }
        );
    }

    #[test]
    fn a_blank_cdrw_is_ready_and_rewritable() {
        let r = Readings {
            media_type: Ok(MEDIA_CDRW),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::Ready { rewritable: true });
    }

    #[test]
    fn a_finished_audio_cd_is_not_blank() {
        // logs/status-finished-audio-cd.txt
        let r = Readings {
            recorder_supported: Err(0xC0AA_0607),
            media_type: Ok(MEDIA_CDROM),
            physically_blank: Ok(false),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NotBlank);
    }

    #[test]
    fn not_physically_blank_is_not_blank() {
        let r = Readings {
            physically_blank: Ok(false),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NotBlank);
    }

    #[test]
    fn recorder_supported_erroring_not_supported_media_is_not_blank() {
        let r = Readings {
            recorder_supported: Err(0xC0AA_0607),
            physically_blank: Err(0x8000_4005),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NotBlank);
    }

    #[test]
    fn a_drive_still_finishing_a_killed_burn_is_busy() {
        // logs/status-after-killed-burn.txt
        let r = Readings {
            recorder_supported: Err(0xC0AA_0207),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::Busy(BusyReason::Finishing));
    }

    #[test]
    fn only_a_successful_false_means_the_drive_cant_burn_audio() {
        let r = Readings {
            recorder_supported: Ok(false),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&r),
            DiscStatus::NotSupported(Unsupported::Drive)
        );
        let unknown = Readings {
            recorder_supported: Err(0x8000_4005),
            ..blank_cdr()
        };
        assert_ne!(
            disc_status(&unknown),
            DiscStatus::NotSupported(Unsupported::Drive)
        );
    }

    #[test]
    fn another_app_holding_the_drive_is_busy_and_named() {
        let r = Readings {
            exclusive_owner: Ok("Windows Media Player".into()),
            recorder_supported: Err(0xC0AA_0210),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&r),
            DiscStatus::Busy(BusyReason::InUseBy(Some("Windows Media Player".into())))
        );
    }

    #[test]
    fn a_locked_drive_without_an_owner_name_is_in_use_by_another_app() {
        let r = Readings {
            exclusive_owner: Ok(String::new()),
            recorder_supported: Err(0xC0AA_0210),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::Busy(BusyReason::InUseBy(None)));
        let unreadable_owner = Readings {
            exclusive_owner: Err(0xC0AA_0210),
            media_type: Err(0xC0AA_0210),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&unreadable_owner),
            DiscStatus::Busy(BusyReason::InUseBy(None))
        );
    }

    #[test]
    fn an_empty_tray_is_no_disc() {
        let r = Readings {
            media_type: Err(0xC0AA_0202),
            physically_blank: Err(0xC0AA_0202),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NoDisc);
        let unknown_type = Readings {
            media_type: Ok(MEDIA_UNKNOWN),
            physically_blank: Ok(false),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&unknown_type), DiscStatus::NoDisc);
    }

    #[test]
    fn an_empty_tray_is_no_disc_though_the_writer_calls_it_not_blank() {
        // `disc-info status` on the UJ240AS with its tray empty.
        let r = Readings {
            exclusive_owner: Ok(String::new()),
            recorder_supported: Err(0xC0AA_0607),
            media_type: Err(0xC0AA_0202),
            physically_blank: Err(0xC0AA_0202),
        };
        assert_eq!(disc_status(&r), DiscStatus::NoDisc);
    }

    #[test]
    fn a_dvd_is_a_disc_burnarr_cant_burn_to() {
        // IMAPI_MEDIA_TYPE_DVDPLUSR = 6
        let r = Readings {
            recorder_supported: Err(0xC0AA_0607),
            media_type: Ok(6),
            physically_blank: Ok(true),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NotSupported(Unsupported::Disc));
        let incompatible = Readings {
            media_type: Err(0xC0AA_0203),
            physically_blank: Err(0xC0AA_0203),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&incompatible),
            DiscStatus::NotSupported(Unsupported::Disc)
        );
    }

    #[test]
    fn upside_down_and_write_protected_discs_are_not_supported() {
        let upside_down = Readings {
            media_type: Err(0xC0AA_0204),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&upside_down),
            DiscStatus::NotSupported(Unsupported::UpsideDown)
        );
        let protected = Readings {
            physically_blank: Err(0xC0AA_0209),
            ..blank_cdr()
        };
        assert_eq!(
            disc_status(&protected),
            DiscStatus::NotSupported(Unsupported::WriteProtected)
        );
    }

    #[test]
    fn unrecognised_errors_never_read_as_ready() {
        let r = Readings {
            physically_blank: Err(0x8000_4005),
            ..blank_cdr()
        };
        assert_eq!(disc_status(&r), DiscStatus::NotSupported(Unsupported::Disc));
    }

    #[test]
    fn imapi_errors_map_to_drive_errors() {
        let cases = [
            (0xC0AA_0202, DriveError::NoDisc),
            (0xC0AA_0606, DriveError::NotBlank),
            (0xC0AA_0607, DriveError::NotBlank),
            (0xC0AA_0203, DriveError::UnsupportedDisc),
            (0xC0AA_0204, DriveError::UpsideDown),
            (0xC0AA_0209, DriveError::WriteProtected),
            (0xC0AA_0207, DriveError::Busy),
            (0xC0AA_0600, DriveError::Busy),
            (0xC0AA_0300, DriveError::Underrun),
            (0x8007_048F, DriveError::Disconnected),
            (0x8000_4005, DriveError::Unknown(0x8000_4005)),
        ];
        for (hr, error) in cases {
            assert_eq!(drive_error(hr, None), error, "{hr:#010x}");
        }
    }

    #[test]
    fn a_drive_that_vanished_reads_as_disconnected() {
        for hr in [0x8007_0037, 0x8007_01B1, 0x8007_048F] {
            let gone = Readings {
                exclusive_owner: Err(hr),
                recorder_supported: Err(hr),
                media_type: Err(hr),
                physically_blank: Err(hr),
            };
            assert!(is_disconnected(&gone), "{hr:#010x}");
        }
        let one_gone = Readings {
            media_type: Err(0x8007_048F),
            ..blank_cdr()
        };
        assert!(is_disconnected(&one_gone));
        assert!(!is_disconnected(&blank_cdr()));
        let no_disc = Readings {
            media_type: Err(E_IMAPI_RECORDER_MEDIA_NO_MEDIA),
            physically_blank: Err(E_IMAPI_RECORDER_MEDIA_NO_MEDIA),
            ..blank_cdr()
        };
        assert!(!is_disconnected(&no_disc));
    }

    #[test]
    fn write_errors_map_to_drive_errors() {
        let cases = [
            // Both spellings of a buffer underrun.
            (0x8004_0227, DriveError::Underrun),
            (0xC0AA_0300, DriveError::Underrun),
            (0xC0AA_0002, DriveError::Cancelled),
            (0xC0AA_0610, DriveError::CantBurnAudio),
            (0x8004_022C, DriveError::WriteError),
            (0xC0AA_0301, DriveError::WriteError),
            (0xC0AA_02FF, DriveError::WriteError),
            (0xC0AA_020D, DriveError::WriteError),
            (0xC0AA_020F, DriveError::WriteError),
            (0x8007_0037, DriveError::Disconnected),
            (0x8007_01B1, DriveError::Disconnected),
        ];
        for (hr, error) in cases {
            assert_eq!(drive_error(hr, None), error, "{hr:#010x}");
        }
    }

    #[test]
    fn a_failure_before_write_media_leaves_the_disc_untouched() {
        assert_eq!(
            write_failure(0xC0AA_0606, None, Writing::NotStarted),
            WriteFailure {
                disc: DiscState::Untouched,
                error: DriveError::NotBlank,
            }
        );
        assert_eq!(
            write_failure(0xC0AA_0210, Some("Nero".into()), Writing::NotStarted),
            WriteFailure {
                disc: DiscState::Untouched,
                error: DriveError::InUseBy(Some("Nero".into())),
            }
        );
    }

    #[test]
    fn a_failure_once_write_media_started_ruins_the_disc() {
        assert_eq!(
            write_failure(0xC0AA_0300, None, Writing::Started),
            WriteFailure {
                disc: DiscState::Ruined,
                error: DriveError::Underrun,
            }
        );
        assert_eq!(
            write_failure(0x8000_4005, None, Writing::Started),
            WriteFailure {
                disc: DiscState::Ruined,
                error: DriveError::Unknown(0x8000_4005),
            }
        );
    }

    #[test]
    fn a_write_burnarr_cancelled_fails_as_cancelled_whatever_the_drive_says() {
        // CancelWrite makes WriteMedia fail; which code it returns doesn't
        // matter.
        for hr in [0xC0AA_0002, 0x8000_4005, 0xC0AA_0300] {
            assert_eq!(
                write_failure(hr, None, Writing::Cancelled),
                WriteFailure {
                    disc: DiscState::Ruined,
                    error: DriveError::Cancelled,
                },
                "{hr:#010x}"
            );
        }
    }

    #[test]
    fn a_locked_drive_error_names_its_owner() {
        assert_eq!(
            drive_error(0xC0AA_0210, Some("Nero".into())),
            DriveError::InUseBy(Some("Nero".into()))
        );
        assert_eq!(
            drive_error(0xC0AA_0210, Some(String::new())),
            DriveError::InUseBy(None)
        );
    }

    #[test]
    fn display_names_drop_imapis_padding() {
        assert_eq!(
            display_name("MATSHITA", "UJ240AS         "),
            "MATSHITA UJ240AS"
        );
        assert_eq!(display_name("  ", "Slim Writer "), "Slim Writer");
        assert_eq!(display_name("", ""), "CD drive");
    }

    #[test]
    fn the_drive_letter_is_the_first_volume_path_without_its_backslash() {
        assert_eq!(drive_letter(&[r"H:\".into()]), Some("H:".into()));
        assert_eq!(
            drive_letter(&[r"C:\mnt\cd\".into(), r"E:\".into()]),
            Some("E:".into())
        );
        assert_eq!(drive_letter(&[]), None);
    }
}
