//! Reading a disc's table of contents, to check by hand that a burn put
//! every track where the layout said (`disc-info toc <letter>`). Read-only:
//! `IOCTL_CDROM_READ_TOC` on the drive's volume, as the probe (#13) did.

use std::fmt;

/// One entry of the TOC: a track, or the lead-out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TocEntry {
    /// The track number, or `None` for the lead-out.
    pub track: Option<u8>,
    /// Where it starts.
    pub lba: i64,
    /// The control nibble: 0 for two-channel audio without pre-emphasis.
    pub control: u8,
}

/// A disc's table of contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toc {
    pub entries: Vec<TocEntry>,
}

impl Toc {
    /// Parses a `CDROM_TOC` (format 0, MSF addresses) as the IOCTL returns
    /// it: a 4-byte header (length, first and last track), then 8 bytes per
    /// track and one for the lead-out (track 0xAA).
    pub fn parse(bytes: &[u8]) -> Option<Toc> {
        let (&first, &last) = (bytes.get(2)?, bytes.get(3)?);
        let count = usize::from(last.checked_sub(first)?) + 2;
        let entries = (0..count)
            .map(|ix| {
                let d = bytes.get(4 + ix * 8..12 + ix * 8)?;
                let (m, s, f) = (i64::from(d[5]), i64::from(d[6]), i64::from(d[7]));
                Some(TocEntry {
                    track: (d[2] != 0xAA).then_some(d[2]),
                    // MSF counts from the start of track 1's pregap.
                    lba: (m * 60 + s) * 75 + f - 150,
                    control: d[1] & 0x0F,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Toc { entries })
    }
}

impl fmt::Display for Toc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for entry in &self.entries {
            let name = match entry.track {
                Some(n) => format!("track {n}"),
                None => "lead-out".to_owned(),
            };
            writeln!(
                f,
                "  {name:<9} LBA {:>6}  control {:#x}",
                entry.lba, entry.control
            )?;
        }
        Ok(())
    }
}

/// Reads the TOC of the disc in `letter` ("H:").
pub fn read_toc(letter: &str) -> windows::core::Result<Toc> {
    use windows::Win32::Foundation::{CloseHandle, E_UNEXPECTED, GENERIC_READ};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::HSTRING;

    /// `IOCTL_CDROM_READ_TOC`.
    const READ_TOC: u32 = 0x0002_4000;

    let path = HSTRING::from(format!(r"\\.\{}", letter.trim_end_matches('\\')));
    let mut buf = [0u8; 804];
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
            READ_TOC,
            None,
            0,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            Some(&mut got),
            None,
        );
        let _ = CloseHandle(handle);
        read?;
    }
    Toc::parse(&buf[..got as usize]).ok_or_else(|| E_UNEXPECTED.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One 8-byte TOC entry at minutes:seconds:frames.
    fn entry(track: u8, (m, s, f): (u8, u8, u8)) -> [u8; 8] {
        [0, 0x10, track, 0, 0, m, s, f]
    }

    #[test]
    fn the_probes_finished_disc_reads_as_its_tracks_and_lead_out() {
        // logs/toc-finished-audio-cd.txt: tracks at 00:02:00, 00:22:00,
        // 00:42:00, lead-out at 01:02:00.
        let mut bytes = vec![0, 34, 1, 3];
        bytes.extend(entry(1, (0, 2, 0)));
        bytes.extend(entry(2, (0, 22, 0)));
        bytes.extend(entry(3, (0, 42, 0)));
        bytes.extend(entry(0xAA, (1, 2, 0)));
        let toc = Toc::parse(&bytes).unwrap();
        let starts: Vec<(Option<u8>, i64)> = toc.entries.iter().map(|e| (e.track, e.lba)).collect();
        assert_eq!(
            starts,
            [
                (Some(1), 0),
                (Some(2), 1_500),
                (Some(3), 3_000),
                (None, 4_500)
            ]
        );
        assert!(toc.entries.iter().all(|e| e.control == 0));
    }

    #[test]
    fn a_short_toc_is_none() {
        assert_eq!(Toc::parse(&[0, 34, 1, 3, 0, 0]), None);
    }
}
