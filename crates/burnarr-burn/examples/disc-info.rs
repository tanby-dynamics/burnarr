//! Checks drives by hand: what IMAPI2 reads and what burnarr makes of it.
//!
//! cargo run -p burnarr-burn --example disc-info -- status [letter]
//! cargo run -p burnarr-burn --example disc-info -- toc <letter>
//! cargo run -p burnarr-burn --example disc-info -- cdtext <letter>
//!
//! `status`: with a letter ("H" or "H:"), only that drive; without, every
//! drive. Read-only apart from `free_sectors`, which prepares and releases
//! the disc the way the Burn dialog does when a ready drive is chosen.
//!
//! `toc`: the burned disc's table of contents (each track's start LBA and
//! the lead-out), to compare with the layout burnarr burned. Read-only.
//!
//! `cdtext`: the disc's and each track's title and artist in its CD-Text
//! (block 0's TITLE and PERFORMER), or that it has none: to check what a
//! burn wrote, or against any commercial CD with CD-Text. Read-only, but only
//! for a drive known to read CD-Text: it can hang others (#52).

#[cfg(windows)]
fn main() {
    use burnarr_burn::Drive;
    use burnarr_burn::imapi::{ImapiDrives, read_toc};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let letter = |l: &String| format!("{}:", l.trim_end_matches([':', '\\']).to_ascii_uppercase());
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("status"), _) => {}
        (Some("toc"), Some(l)) => {
            let letter = letter(l);
            match read_toc(&letter) {
                Ok(toc) => print!("{letter}\n{toc}"),
                Err(e) => {
                    eprintln!("{letter} ERROR {:#010x} {}", e.code().0 as u32, e.message());
                    std::process::exit(1);
                }
            }
            return;
        }
        (Some("cdtext"), Some(l)) => {
            let letter = letter(l);
            match read_cd_text(&letter) {
                Ok(packs) if packs.is_empty() => println!("{letter} no CD-Text"),
                Ok(packs) => {
                    println!(
                        "{letter} CD-Text ({} packs)",
                        packs.len() / burnarr_burn::cd_text::PACK_LEN
                    );
                    let disc = burnarr_burn::cd_text::read(&packs);
                    println!("  disc      {}", title_and_artist_shown(&disc.album));
                    for (ix, track) in disc.tracks.iter().enumerate() {
                        println!("  track {:>2}  {}", ix + 1, title_and_artist_shown(track));
                    }
                }
                Err(e) => {
                    // Drives differ: some answer a disc without CD-Text
                    // with an error rather than with no packs.
                    eprintln!(
                        "{letter} no CD-Text read: ERROR {:#010x} {}",
                        e.code().0 as u32,
                        e.message()
                    );
                    std::process::exit(1);
                }
            }
            return;
        }
        _ => {
            eprintln!(
                "usage: disc-info status [letter] | disc-info toc <letter> | disc-info cdtext <letter>"
            );
            std::process::exit(2);
        }
    }
    let wanted = args.get(1).map(letter);

    let drives: Vec<_> = ImapiDrives
        .all()
        .into_iter()
        .filter(|d| wanted.as_ref().is_none_or(|w| &d.info().letter == w))
        .collect();
    if drives.is_empty() {
        println!(
            "no drive{}",
            wanted.map(|w| format!(" {w}")).unwrap_or_default()
        );
        return;
    }
    for drive in drives {
        let info = drive.info();
        println!("{} {}  ({})", info.letter, info.name, info.id);
        let r = drive.readings();
        println!("  ExclusiveAccessOwner     {}", shown(&r.exclusive_owner));
        println!(
            "  IsRecorderSupported      {}",
            shown(&r.recorder_supported)
        );
        println!("  CurrentPhysicalMediaType {}", shown(&r.media_type));
        println!("  MediaPhysicallyBlank     {}", shown(&r.physically_blank));
        let status = drive.status();
        println!("  status                   {status:?}");
        println!("  badge                    {}", status.badge().label());
        if let Some(reason) = status.reason(&info.letter) {
            println!("  reason                   {reason}");
        }
        println!("  detail                   {}", status.detail());
        println!("  write speeds (sectors/s) {:?}", drive.write_speeds());
        println!(
            "  subcode taken            {} · CD-Text: {}",
            shown(&drive.subcodes()),
            match drive.takes_cd_text() {
                Some(true) => "yes",
                Some(false) => "no, P and Q only",
                None => "the drive doesn't say",
            }
        );
        if status.is_ready() {
            match drive.free_sectors() {
                Ok(free) => println!(
                    "  free sectors             {free} ({:.2} min)",
                    free as f64 / 75.0 / 60.0
                ),
                Err(e) => println!("  free sectors             {e:?}"),
            }
        }
    }
}

/// The CD-Text packs in the lead-in of the disc in `letter` ("H:"), one
/// after another, without the header: `IOCTL_CDROM_READ_TOC_EX` with
/// `CDROM_READ_TOC_EX_FORMAT_CDTEXT`, which returns a `CDROM_TOC_CD_TEXT_DATA`
/// (a big-endian length of what follows it, two reserved bytes) and then
/// 18-byte `CDROM_TOC_CD_TEXT_DATA_BLOCK`s (Microsoft Learn, ntddcdrm.h).
#[cfg(windows)]
fn read_cd_text(letter: &str) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::HSTRING;

    /// `IOCTL_CDROM_READ_TOC_EX`: CTL_CODE(IOCTL_CDROM_BASE, 0x15,
    /// METHOD_BUFFERED, FILE_READ_ACCESS).
    const READ_TOC_EX: u32 = 0x0002_4054;
    /// `CDROM_READ_TOC_EX`: Format (low four bits) `CDROM_READ_TOC_EX_FORMAT_CDTEXT`,
    /// Msf 0, SessionTrack and the reserved bytes 0.
    const CDTEXT: [u8; 4] = [5, 0, 0, 0];

    let path = HSTRING::from(format!(r"\\.\{}", letter.trim_end_matches('\\')));
    // The most CD-Text there can be: 8 blocks of 256 packs of 18 bytes, after
    // the 4-byte header (36,868 bytes), rounded up to a multiple of 256. Not
    // 64 KiB: cdrom.sys refuses an output buffer over 65,535 bytes (the
    // command's allocation length is 16 bits) with ERROR_INVALID_PARAMETER.
    let mut buf = vec![0u8; 0x9100];
    let mut got = 0u32;
    unsafe {
        let handle = CreateFileW(
            &path,
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )?;
        let read = DeviceIoControl(
            handle,
            READ_TOC_EX,
            Some(CDTEXT.as_ptr().cast()),
            CDTEXT.len() as u32,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            Some(&mut got),
            None,
        );
        let _ = CloseHandle(handle);
        read?;
    }
    let got = got as usize;
    let length = match buf[..got.min(2)] {
        [hi, lo] => usize::from(u16::from_be_bytes([hi, lo])),
        _ => 0,
    };
    let end = (2 + length).min(got);
    Ok(buf.get(4..end).unwrap_or_default().to_vec())
}

/// A title and artist from CD-Text: `"Closer" by "Mia"`, with "no title"
/// or "no artist" for one that's blank.
#[cfg(windows)]
fn title_and_artist_shown(text: &burnarr_burn::cd_text::TitleAndArtist<String>) -> String {
    let quoted = |text: &str, none: &str| match text {
        "" => none.to_owned(),
        text => format!("\"{text}\""),
    };
    format!(
        "{} by {}",
        quoted(&text.title, "no title"),
        quoted(&text.artist, "no artist")
    )
}

#[cfg(windows)]
fn shown<T: std::fmt::Debug>(reading: &Result<T, u32>) -> String {
    match reading {
        Ok(v) => format!("{v:?}"),
        Err(hr) => format!("ERROR {hr:#010x}"),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("disc-info reads drives through IMAPI2, so it runs on Windows only");
}
