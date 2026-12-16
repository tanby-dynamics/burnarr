//! What the Failed screen says: a title naming the kind (the disc untouched
//! or ruined, and where the write was), then a body saying what happened and
//! what to do. Pure, so every failure's copy is tested here and the IMAPI
//! drive (#37) only has to map its HRESULTs onto [`DriveError`].

use burnarr_audio::ConvertError;
use burnarr_project::{ReadError, SECTORS_PER_SECOND, time_text};

use crate::drive::{DiscState, DriveError, Unsupported, WriteFailure};
use crate::job::Failure;
use crate::setup::Unburnable;

/// A failed burn, with what the Failed screen needs to say about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub failure: Failure,
    /// The drive's letter: "E:".
    pub drive: String,
    /// Whether the disc is a CD-RW, which a ruined burn leaves needing
    /// erasing rather than useless.
    pub rewritable: bool,
    /// Where the write was when it failed. Only a ruined disc's title uses
    /// it.
    pub at: Stage,
}

/// How far the write got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// The drive hadn't reported any progress yet, or was writing the
    /// lead-in (which includes track 1's pregap).
    #[default]
    LeadIn,
    /// Writing the tracks or the lead-out: the whole percentage written.
    Percent(u32),
    /// Every sector was written; the drive was closing the disc.
    Finishing,
}

/// Not enough free space for the converted audio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempSpace {
    /// Where the cache goes: "C:".
    pub volume: String,
    /// Bytes the converted audio takes.
    pub needs: u64,
    /// Bytes free there.
    pub free: u64,
}

impl Failed {
    /// Whether the disc survived.
    pub fn disc(&self) -> DiscState {
        self.failure.disc()
    }

    pub fn is_cancelled(&self) -> bool {
        self.failure.is_cancelled()
    }

    /// Whether Try again is offered. A track that couldn't be converted has
    /// to be fixed in the project first.
    pub fn can_try_again(&self) -> bool {
        !matches!(self.failure, Failure::Convert { .. })
    }

    /// "Burn stopped · the disc wasn't touched", "Burn failed at 61% · this
    /// CD-R can't be used"…
    pub fn title(&self) -> String {
        if self.disc() == DiscState::Untouched {
            return "Burn stopped · the disc wasn't touched".into();
        }
        let disc = if self.rewritable {
            "this CD-RW needs erasing before it can be reused"
        } else {
            "this CD-R can't be used"
        };
        if self.is_cancelled() {
            return format!("Burn cancelled · {disc}");
        }
        match self.at {
            Stage::LeadIn => format!("Burn failed while writing the lead-in · {disc}"),
            Stage::Percent(percent) => format!("Burn failed at {percent}% · {disc}"),
            Stage::Finishing => format!("Burn failed while finishing · {disc}"),
        }
    }

    /// What happened, then what to do.
    pub fn body(&self) -> String {
        let e = &self.drive;
        match &self.failure {
            Failure::Convert {
                track,
                file_name,
                error,
            } => match error {
                ConvertError::Missing => format!(
                    "Couldn't read track {track}, {file_name}: the file is missing. \
                     Find it or remove the track, then burn again."
                ),
                // Damaged, or audio Burnarr can't convert.
                _ => format!(
                    "Couldn't read track {track}, {file_name}: the file is damaged or isn't \
                     audio Burnarr can read. Replace or remove the track, then burn again."
                ),
            },
            Failure::TempSpace(TempSpace {
                volume,
                needs,
                free,
            }) => format!(
                "Burning needs {} free on {volume} for temporary audio · {} free. \
                 Free up space and try again.",
                megabytes(needs.div_ceil(MB)),
                megabytes(free / MB),
            ),
            Failure::Cache(_) => "Burnarr couldn't write its temporary audio. \
                 Free up space and try again."
                .into(),
            Failure::Cancelled => "Nothing was written. Burn again when you're ready.".into(),
            Failure::Write(WriteFailure {
                disc: DiscState::Untouched,
                error,
            }) => untouched(e, error),
            Failure::Write(WriteFailure {
                disc: DiscState::Ruined,
                error,
            }) => ruined(e, error),
        }
    }

    /// The track to show as an error row once the dialog closes, and why:
    /// a track that couldn't be converted.
    pub fn unreadable_track(&self) -> Option<(usize, ReadError)> {
        match &self.failure {
            Failure::Convert { track, error, .. } => Some((
                *track,
                match error {
                    ConvertError::Missing => ReadError::Missing,
                    _ => ReadError::Unreadable,
                },
            )),
            _ => None,
        }
    }
}

const MB: u64 = 1_000_000;

fn megabytes(mb: u64) -> String {
    format!("{mb} MB")
}

/// "0xC0AA0207": 8-digit uppercase hex.
fn code(hresult: u32) -> String {
    format!("0x{hresult:08X}")
}

/// The body when nothing was written to drive `e`'s disc.
fn untouched(e: &str, error: &DriveError) -> String {
    match error {
        DriveError::NoDisc => {
            format!("There's no disc in drive {e}. Insert a blank CD-R and try again.")
        }
        DriveError::NotBlank => Unburnable::NotBlank.failed_body(e),
        DriveError::UpsideDown => Unburnable::Unsupported(Unsupported::UpsideDown).failed_body(e),
        DriveError::WriteProtected => {
            Unburnable::Unsupported(Unsupported::WriteProtected).failed_body(e)
        }
        DriveError::CantBurnAudio => Unburnable::Unsupported(Unsupported::Drive).failed_body(e),
        DriveError::UnsupportedDisc => Unburnable::Unsupported(Unsupported::Disc).failed_body(e),
        DriveError::DoesNotFit { holds, needs } => format!(
            "This disc holds {} · the project needs {}. \
             Insert an 80-minute CD-R, or remove tracks to fit.",
            time_text(holds / SECTORS_PER_SECOND),
            time_text(needs.div_ceil(SECTORS_PER_SECOND)),
        ),
        DriveError::InUseBy(app) => {
            let app = app.as_deref().unwrap_or("another app");
            format!("Drive {e} is in use by {app}. Close it and try again.")
        }
        DriveError::Busy => format!(
            "Drive {e} is still finishing an earlier job. \
             Wait a moment or eject the disc, then try again."
        ),
        DriveError::Disconnected => {
            format!("Drive {e} was disconnected. Reconnect it and try again.")
        }
        DriveError::Cancelled => "Nothing was written. Burn again when you're ready.".into(),
        DriveError::Underrun | DriveError::WriteError => {
            "The drive couldn't start writing. Check the drive and disc, then try again.".into()
        }
        DriveError::Unknown(hresult) => format!(
            "The drive reported an error Burnarr doesn't recognise ({}). \
             Check the drive and disc, then try again.",
            code(*hresult)
        ),
    }
}

/// The body once writing had started on drive `e`'s disc.
fn ruined(e: &str, error: &DriveError) -> String {
    match error {
        DriveError::Underrun => "The drive ran out of audio to write (buffer underrun). \
             Try a slower write speed or another disc."
            .into(),
        DriveError::Disconnected => format!(
            "Drive {e} was disconnected while writing. Reconnect it and use a new blank CD-R."
        ),
        DriveError::Cancelled => "Insert a new blank CD-R to burn again.".into(),
        DriveError::Unknown(hresult) => format!(
            "The drive reported an error Burnarr doesn't recognise ({}). \
             Try another disc, or a slower write speed.",
            code(*hresult)
        ),
        // A write error, or anything else the drive says once it has
        // started.
        _ => "The drive couldn't write to the disc. Try another disc, or a slower write speed."
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(failure: Failure) -> Failed {
        Failed {
            failure,
            drive: "E:".into(),
            rewritable: false,
            at: Stage::default(),
        }
    }

    fn untouched_by(error: DriveError) -> Failed {
        failed(Failure::Write(WriteFailure {
            disc: DiscState::Untouched,
            error,
        }))
    }

    fn ruined_by(error: DriveError, at: Stage) -> Failed {
        Failed {
            at,
            ..failed(Failure::Write(WriteFailure {
                disc: DiscState::Ruined,
                error,
            }))
        }
    }

    #[test]
    fn an_untouched_disc_says_so_in_the_title() {
        assert_eq!(
            untouched_by(DriveError::NoDisc).title(),
            "Burn stopped · the disc wasn't touched"
        );
    }

    #[test]
    fn a_ruined_disc_names_the_percentage_reached_in_the_program_or_lead_out() {
        assert_eq!(
            ruined_by(DriveError::WriteError, Stage::Percent(61)).title(),
            "Burn failed at 61% · this CD-R can't be used"
        );
    }

    #[test]
    fn a_disc_ruined_in_the_lead_in_or_while_finishing_names_the_stage_not_a_percentage() {
        assert_eq!(
            ruined_by(DriveError::WriteError, Stage::LeadIn).title(),
            "Burn failed while writing the lead-in · this CD-R can't be used"
        );
        assert_eq!(
            ruined_by(DriveError::WriteError, Stage::Finishing).title(),
            "Burn failed while finishing · this CD-R can't be used"
        );
    }

    #[test]
    fn a_cancelled_write_is_titled_cancelled_wherever_it_stopped() {
        let cancelled = ruined_by(DriveError::Cancelled, Stage::Percent(40));
        assert_eq!(
            cancelled.title(),
            "Burn cancelled · this CD-R can't be used"
        );
        assert_eq!(cancelled.body(), "Insert a new blank CD-R to burn again.");
    }

    #[test]
    fn a_ruined_cd_rw_needs_erasing() {
        let rw = |error, at| Failed {
            rewritable: true,
            ..ruined_by(error, at)
        };
        assert_eq!(
            rw(DriveError::WriteError, Stage::Percent(61)).title(),
            "Burn failed at 61% · this CD-RW needs erasing before it can be reused"
        );
        assert_eq!(
            rw(DriveError::Cancelled, Stage::LeadIn).title(),
            "Burn cancelled · this CD-RW needs erasing before it can be reused"
        );
        assert_eq!(
            Failed {
                rewritable: true,
                ..untouched_by(DriveError::NotBlank)
            }
            .title(),
            "Burn stopped · the disc wasn't touched"
        );
    }

    #[test]
    fn every_untouched_case_has_its_body() {
        let cases = [
            (
                DriveError::NoDisc,
                "There's no disc in drive E:. Insert a blank CD-R and try again.",
            ),
            (
                DriveError::NotBlank,
                "The disc in drive E: isn't blank. Insert a blank CD-R and try again.",
            ),
            (
                DriveError::UpsideDown,
                "The disc in drive E: is upside down. Turn it label side up and try again.",
            ),
            (
                DriveError::WriteProtected,
                "The disc in drive E: is write-protected. Insert a blank CD-R and try again.",
            ),
            (
                DriveError::CantBurnAudio,
                "Drive E: can't burn audio CDs. Choose another drive and try again.",
            ),
            (
                DriveError::UnsupportedDisc,
                "Drive E: holds a disc Burnarr can't burn to. Insert a blank CD-R and try again.",
            ),
            (
                // 74:00 and 78:10 (rounded up), in sectors.
                DriveError::DoesNotFit {
                    holds: 333_000,
                    needs: 351_701,
                },
                "This disc holds 74:00 · the project needs 78:10. \
                 Insert an 80-minute CD-R, or remove tracks to fit.",
            ),
            (
                DriveError::InUseBy(Some("Windows Media Player".into())),
                "Drive E: is in use by Windows Media Player. Close it and try again.",
            ),
            (
                DriveError::InUseBy(None),
                "Drive E: is in use by another app. Close it and try again.",
            ),
            (
                DriveError::Busy,
                "Drive E: is still finishing an earlier job. \
                 Wait a moment or eject the disc, then try again.",
            ),
            (
                DriveError::Disconnected,
                "Drive E: was disconnected. Reconnect it and try again.",
            ),
            (
                DriveError::Unknown(0xC0AA_0301),
                "The drive reported an error Burnarr doesn't recognise (0xC0AA0301). \
                 Check the drive and disc, then try again.",
            ),
        ];
        for (error, body) in cases {
            assert_eq!(untouched_by(error).body(), body);
        }
    }

    #[test]
    fn every_ruined_case_has_its_body() {
        let cases = [
            (
                DriveError::Underrun,
                "The drive ran out of audio to write (buffer underrun). \
                 Try a slower write speed or another disc.",
            ),
            (
                DriveError::WriteError,
                "The drive couldn't write to the disc. Try another disc, or a slower write speed.",
            ),
            (
                DriveError::Disconnected,
                "Drive E: was disconnected while writing. Reconnect it and use a new blank CD-R.",
            ),
            (
                DriveError::Cancelled,
                "Insert a new blank CD-R to burn again.",
            ),
            (
                DriveError::Unknown(0xC0AA_0204),
                "The drive reported an error Burnarr doesn't recognise (0xC0AA0204). \
                 Try another disc, or a slower write speed.",
            ),
        ];
        for (error, body) in cases {
            assert_eq!(ruined_by(error, Stage::Percent(10)).body(), body);
        }
    }

    #[test]
    fn unknown_codes_are_8_digit_uppercase_hex() {
        assert!(
            untouched_by(DriveError::Unknown(0xA))
                .body()
                .contains("(0x0000000A)")
        );
    }

    #[test]
    fn temp_space_says_how_much_is_needed_and_free() {
        let failure = failed(Failure::TempSpace(TempSpace {
            volume: "C:".into(),
            // A full 80-minute disc: 360,000 sectors of 2,352 bytes.
            needs: 846_720_000,
            free: 312_400_000,
        }));
        assert_eq!(failure.title(), "Burn stopped · the disc wasn't touched");
        assert_eq!(
            failure.body(),
            "Burning needs 847 MB free on C: for temporary audio · 312 MB free. \
             Free up space and try again."
        );
    }

    #[test]
    fn a_track_that_fails_to_convert_names_the_track_and_offers_no_try_again() {
        let missing = failed(Failure::Convert {
            track: 4,
            file_name: "Song.flac".into(),
            error: ConvertError::Missing,
        });
        assert_eq!(
            missing.body(),
            "Couldn't read track 4, Song.flac: the file is missing. \
             Find it or remove the track, then burn again."
        );
        assert!(!missing.can_try_again());
        assert_eq!(missing.unreadable_track(), Some((4, ReadError::Missing)));

        let damaged = failed(Failure::Convert {
            track: 4,
            file_name: "Song.flac".into(),
            error: ConvertError::Unreadable,
        });
        assert_eq!(
            damaged.body(),
            "Couldn't read track 4, Song.flac: the file is damaged or isn't audio Burnarr \
             can read. Replace or remove the track, then burn again."
        );
        assert_eq!(damaged.unreadable_track(), Some((4, ReadError::Unreadable)));
    }

    #[test]
    fn drive_failures_offer_try_again() {
        assert!(untouched_by(DriveError::NoDisc).can_try_again());
        assert!(ruined_by(DriveError::WriteError, Stage::LeadIn).can_try_again());
        assert_eq!(untouched_by(DriveError::NoDisc).unreadable_track(), None);
    }
}
