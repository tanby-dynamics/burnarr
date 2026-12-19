//! What the Burn dialog's setup says about a drive: its badge, the footer's
//! situation or the reason Burn is off, whether the project fits on the
//! disc, and the write speeds to offer. Pure, so the copy is tested here
//! and every drive (fake or IMAPI) reads the same.

use std::fmt;

use burnarr_project::{GAP_SECTORS, SECTORS_PER_SECOND, time_text};

use crate::cd_text::CdText;
use crate::drive::{BusyReason, DiscStatus, Drive, DriveError, Unsupported};

/// A drive's badge on its choice card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Ready,
    NoDisc,
    NotBlank,
    NotSupported,
    Busy,
}

impl Badge {
    /// The badge's text: "READY", "NO DISC"…
    pub fn label(self) -> &'static str {
        match self {
            Badge::Ready => "READY",
            Badge::NoDisc => "NO DISC",
            Badge::NotBlank => "NOT BLANK",
            Badge::NotSupported => "NOT SUPPORTED",
            Badge::Busy => "BUSY",
        }
    }
}

impl DiscStatus {
    pub fn badge(&self) -> Badge {
        match self {
            DiscStatus::Ready { .. } => Badge::Ready,
            DiscStatus::NoDisc => Badge::NoDisc,
            DiscStatus::NotBlank => Badge::NotBlank,
            DiscStatus::NotSupported(_) => Badge::NotSupported,
            DiscStatus::Busy(_) => Badge::Busy,
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, DiscStatus::Ready { .. })
    }

    /// Why Burn is off with this drive chosen, or `None` when it's ready.
    /// `letter` is the drive's, "G:".
    pub fn reason(&self, letter: &str) -> Option<String> {
        let g = letter;
        Some(match self {
            DiscStatus::Ready { .. } => return None,
            DiscStatus::NoDisc => format!("Insert a blank CD-R in drive {g}"),
            DiscStatus::NotBlank => Unburnable::NotBlank.reason(g),
            DiscStatus::NotSupported(why) => Unburnable::Unsupported(*why).reason(g),
            DiscStatus::Busy(BusyReason::InUseBy(app)) => {
                let app = app.as_deref().unwrap_or("another app");
                format!("Drive {g} is in use by {app} · close it to burn here")
            }
            DiscStatus::Busy(BusyReason::Finishing) => format!(
                "Drive {g} is still finishing an earlier job · if it stays busy, eject the disc"
            ),
        })
    }

    /// The choice card's one-line detail: "Blank CD-R", "Tray empty"…
    pub fn detail(&self) -> &'static str {
        match self {
            DiscStatus::Ready { rewritable: false } => "Blank CD-R",
            DiscStatus::Ready { rewritable: true } => "Blank CD-RW",
            DiscStatus::NoDisc => "Tray empty",
            DiscStatus::NotBlank => "Disc has data",
            DiscStatus::NotSupported(Unsupported::Drive) => "Can't burn audio CDs",
            DiscStatus::NotSupported(Unsupported::Disc) => "Not a CD-R or CD-RW",
            DiscStatus::NotSupported(Unsupported::UpsideDown) => "Disc upside down",
            DiscStatus::NotSupported(Unsupported::WriteProtected) => "Disc write-protected",
            DiscStatus::Busy(_) => "In use",
        }
    }
}

/// A disc or drive that can't be burned, which setup's footer and a failed
/// burn's body name the same way: what's wrong, then what to do.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Unburnable {
    NotBlank,
    Unsupported(Unsupported),
}

impl Unburnable {
    /// What's wrong with drive `g`: "The disc in drive G: isn't blank".
    fn what(self, g: &str) -> String {
        match self {
            Unburnable::NotBlank => format!("The disc in drive {g} isn't blank"),
            Unburnable::Unsupported(Unsupported::Drive) => {
                format!("Drive {g} can't burn audio CDs")
            }
            Unburnable::Unsupported(Unsupported::Disc) => {
                format!("Drive {g} holds a disc Burnarr can't burn to")
            }
            Unburnable::Unsupported(Unsupported::UpsideDown) => {
                format!("The disc in drive {g} is upside down")
            }
            Unburnable::Unsupported(Unsupported::WriteProtected) => {
                format!("The disc in drive {g} is write-protected")
            }
        }
    }

    /// What to do, in lower case: "insert a blank CD-R".
    fn fix(self) -> &'static str {
        match self {
            Unburnable::NotBlank
            | Unburnable::Unsupported(Unsupported::Disc | Unsupported::WriteProtected) => {
                "insert a blank CD-R"
            }
            Unburnable::Unsupported(Unsupported::Drive) => "choose another drive",
            Unburnable::Unsupported(Unsupported::UpsideDown) => "turn it label side up",
        }
    }

    /// Setup's reason Burn is off: "The disc in drive G: isn't blank ·
    /// insert a blank CD-R".
    pub(crate) fn reason(self, g: &str) -> String {
        format!("{} · {}", self.what(g), self.fix())
    }

    /// A failed burn's body: "The disc in drive E: isn't blank. Insert a
    /// blank CD-R and try again."
    pub(crate) fn failed_body(self, e: &str) -> String {
        let fix = self.fix();
        let mut chars = fix.chars();
        let fix = chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or_default();
        format!("{}. {fix} and try again.", self.what(e))
    }
}

/// Setup's note on the CD-Text to write, `text`, with a drive that `takes`
/// it or not (`None`: it doesn't say, or hasn't yet). It never turns Burn
/// off.
pub fn cd_text_note(text: Option<&CdText>, takes: Option<bool>) -> Option<&'static str> {
    let text = text?;
    if takes == Some(false) {
        Some("This drive can't write CD-Text · titles and artists won't be on the disc")
    } else if text.is_shortened() {
        Some("Some titles and artists will be shortened to fit on the disc")
    } else {
        None
    }
}

/// What setup learns about a ready disc once it's chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscCheck {
    /// `LastPossibleStartOfLeadout`: the sectors after track 1's pregap.
    pub free_sectors: u64,
    /// The speeds the drive offers for this disc, in sectors a second.
    pub write_speeds: Vec<u32>,
}

impl DiscCheck {
    /// Reads the disc in `drive`: how much it holds, then its write speeds.
    /// Slow on a real drive, so run it off the UI thread.
    pub fn read(drive: &dyn Drive) -> Result<Self, DriveError> {
        Ok(Self {
            free_sectors: drive.free_sectors()?,
            write_speeds: drive.write_speeds(),
        })
    }

    /// What the disc holds in the project's terms (used sectors, which
    /// count track 1's 2-second pregap).
    pub fn holds(&self) -> u64 {
        self.free_sectors + GAP_SECTORS
    }
}

/// The chosen drive, as setup knows it.
#[derive(Clone, Copy, Debug)]
pub struct Chosen<'a> {
    pub letter: &'a str,
    /// None until the drive's status has been read.
    pub status: Option<&'a DiscStatus>,
    /// The ready disc's check: `None` until it has been read.
    pub check: Option<&'a Result<DiscCheck, DriveError>>,
}

/// The setup footer's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Footer {
    /// How the project fits: Burn is on.
    Fits(String),
    /// Why Burn is off, in yellow.
    Reason(String),
}

impl Footer {
    /// The footer for the chosen drive (`None`: there are no drives) and a
    /// project using `used_sectors`.
    pub fn new(chosen: Option<Chosen<'_>>, used_sectors: u64) -> Self {
        let Some(chosen) = chosen else {
            return Footer::Reason("Connect a drive that can burn CDs".into());
        };
        let letter = chosen.letter;
        let Some(status) = chosen.status else {
            return Footer::Reason(format!("Checking drive {letter}…"));
        };
        if let Some(reason) = status.reason(letter) {
            return Footer::Reason(reason);
        }
        match chosen.check {
            None => Footer::Reason(format!("Checking the disc in drive {letter}…")),
            Some(Err(error)) => Footer::Reason(check_failed(letter, error)),
            Some(Ok(check)) => {
                let holds = check.holds();
                let used = time_text(used_sectors.div_ceil(SECTORS_PER_SECOND));
                if used_sectors > holds {
                    Footer::Reason(format!(
                        "This disc holds {} · the project needs {used}",
                        time_text(holds / SECTORS_PER_SECOND)
                    ))
                } else {
                    Footer::Fits(format!(
                        "{used} fits on this disc · {} spare",
                        time_text((holds - used_sectors) / SECTORS_PER_SECOND)
                    ))
                }
            }
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Footer::Fits(text) | Footer::Reason(text) => text,
        }
    }

    /// The reason Burn is off, if it is.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Footer::Fits(_) => None,
            Footer::Reason(text) => Some(text),
        }
    }
}

/// How fast to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WriteSpeed {
    /// As fast as the drive goes (the default).
    #[default]
    Max,
    /// Sectors a second: 75 is 1×.
    SectorsPerSecond(u32),
}

/// One write speed to offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeedOption {
    pub speed: WriteSpeed,
    /// "MAX", "24×", "4× · safest".
    pub label: String,
}

/// MAX, then each speed the drive reports (sectors a second), fastest
/// first, as ×; the slowest is marked "· safest".
pub fn speed_options(speeds: &[u32]) -> Vec<SpeedOption> {
    let mut speeds = speeds.to_vec();
    speeds.sort_unstable_by(|a, b| b.cmp(a));
    speeds.dedup();
    let slowest = speeds.last().copied();
    let max = SpeedOption {
        speed: WriteSpeed::Max,
        label: WriteSpeed::Max.to_string(),
    };
    std::iter::once(max)
        .chain(speeds.into_iter().map(|rate| {
            let speed = WriteSpeed::SectorsPerSecond(rate);
            let label = if Some(rate) == slowest {
                format!("{speed} · safest")
            } else {
                speed.to_string()
            };
            SpeedOption { speed, label }
        }))
        .collect()
}

/// Why Burn is off when reading a ready disc failed: the disc changed
/// under it, or the drive couldn't say.
fn check_failed(letter: &str, error: &DriveError) -> String {
    let status = match error {
        DriveError::NoDisc => DiscStatus::NoDisc,
        DriveError::NotBlank => DiscStatus::NotBlank,
        DriveError::UpsideDown => DiscStatus::NotSupported(Unsupported::UpsideDown),
        DriveError::WriteProtected => DiscStatus::NotSupported(Unsupported::WriteProtected),
        DriveError::CantBurnAudio => DiscStatus::NotSupported(Unsupported::Drive),
        DriveError::UnsupportedDisc => DiscStatus::NotSupported(Unsupported::Disc),
        DriveError::InUseBy(app) => DiscStatus::Busy(BusyReason::InUseBy(app.clone())),
        DriveError::Busy => DiscStatus::Busy(BusyReason::Finishing),
        DriveError::Disconnected => {
            return format!("Drive {letter} was disconnected · reconnect it");
        }
        _ => {
            return format!(
                "Couldn't read the disc in drive {letter} · eject it and insert it again"
            );
        }
    };
    status.reason(letter).unwrap_or_default()
}

impl fmt::Display for WriteSpeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteSpeed::Max => f.write_str("MAX"),
            WriteSpeed::SectorsPerSecond(rate) => {
                let times = (*rate + SECTORS_PER_SECOND as u32 / 2) / SECTORS_PER_SECOND as u32;
                write!(f, "{}×", times.max(1))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use burnarr_project::AdaptedText;

    use super::*;
    use crate::cd_text::{DiscText, TitleAndArtist};

    /// CD-Text for 99 tracks whose titles and artists are all `text`.
    fn cd_text(text: &str) -> CdText {
        let track = TitleAndArtist {
            title: AdaptedText::adapt(text),
            artist: AdaptedText::adapt(text),
        };
        CdText::encode(&DiscText {
            album: TitleAndArtist::default(),
            tracks: vec![track; 99],
        })
        .unwrap()
    }

    #[test]
    fn the_cd_text_note_says_what_wont_reach_the_disc() {
        let cant = "This drive can't write CD-Text · titles and artists won't be on the disc";
        let shortened = "Some titles and artists will be shortened to fit on the disc";
        let fits = cd_text("Mia");
        let long = cd_text(&"x".repeat(80));
        for (text, takes, note) in [
            (None, Some(false), None),
            (None, None, None),
            (Some(&fits), Some(false), Some(cant)),
            (Some(&fits), Some(true), None),
            (Some(&fits), None, None),
            // Nothing is shortened on a disc that gets no CD-Text.
            (Some(&long), Some(false), Some(cant)),
            (Some(&long), Some(true), Some(shortened)),
            (Some(&long), None, Some(shortened)),
        ] {
            assert_eq!(cd_text_note(text, takes), note, "{takes:?}");
        }
    }

    fn reason(status: DiscStatus) -> Option<String> {
        status.reason("G:")
    }

    #[test]
    fn each_status_has_its_badge() {
        let cases = [
            (DiscStatus::Ready { rewritable: false }, "READY"),
            (DiscStatus::NoDisc, "NO DISC"),
            (DiscStatus::NotBlank, "NOT BLANK"),
            (
                DiscStatus::NotSupported(Unsupported::Drive),
                "NOT SUPPORTED",
            ),
            (
                DiscStatus::NotSupported(Unsupported::UpsideDown),
                "NOT SUPPORTED",
            ),
            (DiscStatus::Busy(BusyReason::Finishing), "BUSY"),
            (DiscStatus::Busy(BusyReason::InUseBy(None)), "BUSY"),
        ];
        for (status, label) in cases {
            assert_eq!(status.badge().label(), label, "{status:?}");
        }
    }

    #[test]
    fn a_ready_disc_has_no_reason() {
        assert_eq!(reason(DiscStatus::Ready { rewritable: true }), None);
    }

    #[test]
    fn each_unready_status_says_what_to_do() {
        let cases = [
            (DiscStatus::NoDisc, "Insert a blank CD-R in drive G:"),
            (
                DiscStatus::NotBlank,
                "The disc in drive G: isn't blank · insert a blank CD-R",
            ),
            (
                DiscStatus::NotSupported(Unsupported::Drive),
                "Drive G: can't burn audio CDs · choose another drive",
            ),
            (
                DiscStatus::NotSupported(Unsupported::Disc),
                "Drive G: holds a disc Burnarr can't burn to · insert a blank CD-R",
            ),
            (
                DiscStatus::NotSupported(Unsupported::UpsideDown),
                "The disc in drive G: is upside down · turn it label side up",
            ),
            (
                DiscStatus::NotSupported(Unsupported::WriteProtected),
                "The disc in drive G: is write-protected · insert a blank CD-R",
            ),
            (
                DiscStatus::Busy(BusyReason::InUseBy(Some("Windows Media Player".into()))),
                "Drive G: is in use by Windows Media Player · close it to burn here",
            ),
            (
                DiscStatus::Busy(BusyReason::InUseBy(None)),
                "Drive G: is in use by another app · close it to burn here",
            ),
            (
                DiscStatus::Busy(BusyReason::Finishing),
                "Drive G: is still finishing an earlier job · if it stays busy, eject the disc",
            ),
        ];
        for (status, text) in cases {
            assert_eq!(reason(status).as_deref(), Some(text));
        }
    }

    #[test]
    fn with_no_drives_the_footer_asks_for_one() {
        assert_eq!(
            Footer::new(None, 1_000),
            Footer::Reason("Connect a drive that can burn CDs".into())
        );
    }

    #[test]
    fn an_unready_drive_puts_its_reason_in_the_footer() {
        let status = DiscStatus::NoDisc;
        let chosen = Chosen {
            letter: "G:",
            status: Some(&status),
            check: None,
        };
        assert_eq!(
            Footer::new(Some(chosen), 1_000).reason(),
            Some("Insert a blank CD-R in drive G:")
        );
    }

    #[test]
    fn a_ready_disc_is_checked_before_burn_turns_on() {
        let status = DiscStatus::Ready { rewritable: false };
        let chosen = Chosen {
            letter: "E:",
            status: Some(&status),
            check: None,
        };
        assert_eq!(
            Footer::new(Some(chosen), 1_000).reason(),
            Some("Checking the disc in drive E:…")
        );
    }

    /// 33:32 used, rounded up: 33:31 and 1 sector.
    const USED: u64 = (33 * 60 + 31) * 75 + 1;

    #[test]
    fn a_project_that_fits_shows_the_time_used_and_spare() {
        let status = DiscStatus::Ready { rewritable: false };
        // A disc that holds exactly 80:00 with the pregap.
        let check = Ok(DiscCheck {
            free_sectors: 360_000 - 150,
            write_speeds: vec![],
        });
        let chosen = Chosen {
            letter: "E:",
            status: Some(&status),
            check: Some(&check),
        };
        assert_eq!(
            Footer::new(Some(chosen), USED),
            Footer::Fits("33:32 fits on this disc · 46:28 spare".into())
        );
    }

    #[test]
    fn a_project_that_doesnt_fit_turns_burn_off() {
        let status = DiscStatus::Ready { rewritable: false };
        // A 74-minute disc; the project needs 78:09 and a bit.
        let check = Ok(DiscCheck {
            free_sectors: 74 * 60 * 75 - 150,
            write_speeds: vec![],
        });
        let chosen = Chosen {
            letter: "E:",
            status: Some(&status),
            check: Some(&check),
        };
        let needs = (78 * 60 + 9) * 75 + 1;
        assert_eq!(
            Footer::new(Some(chosen), needs).reason(),
            Some("This disc holds 74:00 · the project needs 78:10")
        );
    }

    #[test]
    fn a_project_that_fills_the_disc_exactly_fits() {
        let status = DiscStatus::Ready { rewritable: false };
        let check = Ok(DiscCheck {
            free_sectors: 359_846,
            write_speeds: vec![],
        });
        let chosen = Chosen {
            letter: "E:",
            status: Some(&status),
            check: Some(&check),
        };
        assert!(Footer::new(Some(chosen), 359_996).reason().is_none());
        assert!(Footer::new(Some(chosen), 359_997).reason().is_some());
    }

    #[test]
    fn a_check_that_finds_the_tray_empty_says_so() {
        let status = DiscStatus::Ready { rewritable: false };
        let check = Err(DriveError::NoDisc);
        let chosen = Chosen {
            letter: "E:",
            status: Some(&status),
            check: Some(&check),
        };
        assert_eq!(
            Footer::new(Some(chosen), 1_000).reason(),
            Some("Insert a blank CD-R in drive E:")
        );
    }

    #[test]
    fn speeds_are_max_then_fastest_first_with_the_slowest_safest() {
        // What a real USB drive reported for a blank 80-minute CD-R (#13).
        let labels: Vec<String> = speed_options(&[300, 1800, 1199, 900, 599])
            .into_iter()
            .map(|option| option.label)
            .collect();
        assert_eq!(
            labels,
            ["MAX", "24×", "16×", "12×", "8×", "4× · safest"].map(String::from)
        );
    }

    #[test]
    fn max_comes_first_and_stands_alone_without_reported_speeds() {
        let options = speed_options(&[]);
        assert_eq!(
            options,
            [SpeedOption {
                speed: WriteSpeed::Max,
                label: "MAX".into()
            }]
        );
        assert_eq!(
            speed_options(&[600])[1].speed,
            WriteSpeed::SectorsPerSecond(600)
        );
    }
}
