//! A drive that burns nothing: scripted for tests, and chosen in debug builds
//! with `BURNARR_FAKE_DRIVE=1`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use burnarr_project::{DiscLayout, GAP_SECTORS};

use crate::RawProgress;
use crate::cd_text::CdText;
use crate::drive::{
    BurnContent, Cancel, CdTextOutcome, DiscState, DiscStatus, Drive, DriveError, DriveInfo,
    DriveList, WriteFailure,
};
use crate::setup::WriteSpeed;

/// Sectors of lead-in before track 1's pregap, as a real 80-minute CD-R
/// reported them (the IMAPI2 probe, #13).
const LEAD_IN: u64 = 11_484;
/// Sectors of lead-out after the last track, as the same disc reported.
const LEAD_OUT: u64 = 6_750;
/// What a real 80-minute CD-R holds.
const FREE_SECTORS: u64 = 359_846;
/// The speeds the same drive offered for that disc, in sectors a second:
/// 24×, 16×, 12×, 8× and 4×.
const WRITE_SPEEDS: [u32; 5] = [1800, 1199, 900, 599, 300];

/// What a [`FakeDrive`] was asked to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub layout: DiscLayout,
    /// The track files it was handed, in order.
    pub files: Vec<PathBuf>,
    /// Each file's content, read as the write began.
    pub tracks: Vec<Vec<u8>>,
    pub speed: WriteSpeed,
    /// The CD-Text it was asked to write; `None` too for a drive
    /// [`FakeDrive::without_cd_text`] or [`FakeDrive::losing_cd_text`], which
    /// leaves it out as a real one does.
    pub cd_text: Option<CdText>,
}

#[derive(Debug)]
struct Script {
    statuses: VecDeque<DiscStatus>,
    status: DiscStatus,
    free_sectors: u64,
    write_speeds: Vec<u32>,
    takes_cd_text: Option<bool>,
    loses_cd_text: bool,
    cd_text_asks: usize,
    step: u64,
    delay: Duration,
    fail_before_writing: Option<DriveError>,
    fail_at: Option<(i64, DriveError)>,
    fail_finishing: Option<DriveError>,
    written: Option<Written>,
    status_reads: usize,
    ejects: usize,
    /// False once [`FakeDrive::unplug`] has been called.
    connected: bool,
}

/// A scriptable drive that records what it was asked to do. Clones share
/// the script and the record, so a test keeps one to look at afterwards.
#[derive(Clone, Debug)]
pub struct FakeDrive {
    info: DriveInfo,
    script: Arc<Mutex<Script>>,
}

impl FakeDrive {
    /// A drive holding a blank 80-minute CD-R, reporting progress every 75
    /// sectors with no delay.
    pub fn new(letter: &str, name: &str) -> Self {
        Self {
            info: DriveInfo {
                id: format!("fake {letter}"),
                letter: letter.to_owned(),
                name: name.to_owned(),
            },
            script: Arc::new(Mutex::new(Script {
                statuses: VecDeque::new(),
                status: DiscStatus::Ready { rewritable: false },
                free_sectors: FREE_SECTORS,
                write_speeds: WRITE_SPEEDS.to_vec(),
                takes_cd_text: Some(true),
                loses_cd_text: false,
                cd_text_asks: 0,
                step: 75,
                delay: Duration::ZERO,
                fail_before_writing: None,
                fail_at: None,
                fail_finishing: None,
                written: None,
                status_reads: 0,
                ejects: 0,
                connected: true,
            })),
        }
    }

    fn edit(self, change: impl FnOnce(&mut Script)) -> Self {
        change(&mut self.script.lock().unwrap());
        self
    }

    /// Each `status()` call answers the next of these; the last one stays.
    pub fn with_statuses(self, statuses: impl IntoIterator<Item = DiscStatus>) -> Self {
        self.edit(|s| s.statuses = statuses.into_iter().collect())
    }

    pub fn with_free_sectors(self, sectors: u64) -> Self {
        self.edit(|s| s.free_sectors = sectors)
    }

    /// The speeds it offers, in sectors a second.
    pub fn with_write_speeds(self, speeds: impl IntoIterator<Item = u32>) -> Self {
        self.edit(|s| s.write_speeds = speeds.into_iter().collect())
    }

    /// It takes only P and Q subcode, so it can't write CD-Text.
    pub fn without_cd_text(self) -> Self {
        self.edit(|s| s.takes_cd_text = Some(false))
    }

    /// It doesn't say whether it can write CD-Text.
    pub fn silent_about_cd_text(self) -> Self {
        self.edit(|s| s.takes_cd_text = None)
    }

    /// It says it can write CD-Text, then something goes wrong with it and
    /// the disc is burned without.
    pub fn losing_cd_text(self) -> Self {
        self.edit(|s| s.loses_cd_text = true)
    }

    /// Reports progress every `sectors` sectors.
    pub fn with_step(self, sectors: u64) -> Self {
        self.edit(|s| s.step = sectors.max(1))
    }

    /// Waits this long at each progress event, like a real drive's pace.
    pub fn with_delay(self, delay: Duration) -> Self {
        self.edit(|s| s.delay = delay)
    }

    /// The write fails before anything is written: the disc is untouched.
    pub fn failing_before_writing(self, error: DriveError) -> Self {
        self.edit(|s| s.fail_before_writing = Some(error))
    }

    /// The write fails once it reaches `lba`: the disc is ruined.
    pub fn failing_at(self, lba: i64, error: DriveError) -> Self {
        self.edit(|s| s.fail_at = Some((lba, error)))
    }

    /// The write fails after its last progress event, while the drive
    /// closes the disc: the disc is ruined.
    pub fn failing_while_finishing(self, error: DriveError) -> Self {
        self.edit(|s| s.fail_finishing = Some(error))
    }

    /// Pulls the drive's cable, from now on: every call to it fails as
    /// disconnected, and a write fails before touching the disc.
    pub fn unplug(&self) {
        self.script.lock().unwrap().connected = false;
    }

    /// What the last write was handed, if there was one.
    pub fn written(&self) -> Option<Written> {
        self.script.lock().unwrap().written.clone()
    }

    /// How many times `status()` has been asked.
    pub fn status_reads(&self) -> usize {
        self.script.lock().unwrap().status_reads
    }

    /// How many times it was asked whether it can write CD-Text.
    pub fn cd_text_asks(&self) -> usize {
        self.script.lock().unwrap().cd_text_asks
    }

    /// How many times the tray was opened.
    pub fn ejects(&self) -> usize {
        self.script.lock().unwrap().ejects
    }
}

impl Drive for FakeDrive {
    fn info(&self) -> DriveInfo {
        self.info.clone()
    }

    fn is_connected(&self) -> bool {
        self.script.lock().unwrap().connected
    }

    fn status(&self) -> DiscStatus {
        let mut script = self.script.lock().unwrap();
        script.status_reads += 1;
        if let Some(next) = script.statuses.pop_front() {
            script.status = next;
        }
        script.status.clone()
    }

    fn free_sectors(&self) -> Result<u64, DriveError> {
        let script = self.script.lock().unwrap();
        if !script.connected {
            return Err(DriveError::Disconnected);
        }
        Ok(script.free_sectors)
    }

    fn write_speeds(&self) -> Vec<u32> {
        self.script.lock().unwrap().write_speeds.clone()
    }

    fn takes_cd_text(&self) -> Option<bool> {
        let mut script = self.script.lock().unwrap();
        script.cd_text_asks += 1;
        script.takes_cd_text
    }

    fn write(
        &self,
        content: &BurnContent,
        speed: WriteSpeed,
        on_progress: &mut dyn FnMut(RawProgress),
        cancel: &Cancel,
    ) -> Result<CdTextOutcome, WriteFailure> {
        let BurnContent {
            layout,
            track_files,
            cd_text,
        } = content;
        let (outcome, step, delay, fail_at, fail_finishing) = {
            let mut script = self.script.lock().unwrap();
            if !script.connected {
                return Err(WriteFailure {
                    disc: DiscState::Untouched,
                    error: DriveError::Disconnected,
                });
            }
            if let Some(error) = script.fail_before_writing.clone() {
                return Err(WriteFailure {
                    disc: DiscState::Untouched,
                    error,
                });
            }
            let tracks = track_files
                .iter()
                .map(|file| std::fs::read(file).unwrap_or_default())
                .collect();
            let leaves_out = script.takes_cd_text == Some(false) || script.loses_cd_text;
            let cd_text = cd_text.clone().filter(|_| !leaves_out);
            let outcome = match cd_text {
                Some(_) => CdTextOutcome::Sent,
                None => CdTextOutcome::LeftOut,
            };
            script.written = Some(Written {
                layout: layout.clone(),
                files: track_files.clone(),
                tracks,
                speed,
                cd_text,
            });
            (
                outcome,
                script.step,
                script.delay,
                script.fail_at.clone(),
                script.fail_finishing.clone(),
            )
        };
        let audio_end = layout
            .tracks()
            .last()
            .map_or(0, |t| t.start_lba() + t.sectors());
        let start_lba = -((GAP_SECTORS + LEAD_IN) as i64);
        let sector_count = GAP_SECTORS + LEAD_IN + audio_end + LEAD_OUT;
        let last = start_lba + sector_count as i64 - 1;
        let mut lba = start_lba;
        loop {
            if cancel.is_set() {
                return Err(ruined(DriveError::Cancelled));
            }
            if let Some((at, error)) = &fail_at
                && lba >= *at
            {
                return Err(ruined(error.clone()));
            }
            on_progress(RawProgress {
                start_lba,
                sector_count,
                last_written_lba: lba,
            });
            if lba == last {
                return fail_finishing.map_or(Ok(outcome), |error| Err(ruined(error)));
            }
            std::thread::sleep(delay);
            lba = (lba + step as i64).min(last);
        }
    }

    fn eject(&self) -> Result<(), DriveError> {
        let mut script = self.script.lock().unwrap();
        if !script.connected {
            return Err(DriveError::Disconnected);
        }
        script.ejects += 1;
        Ok(())
    }
}

fn ruined(error: DriveError) -> WriteFailure {
    WriteFailure {
        disc: DiscState::Ruined,
        error,
    }
}

/// A fixed set of fake drives.
pub struct FakeDrives(pub Vec<FakeDrive>);

impl DriveList for FakeDrives {
    fn drives(&self) -> Vec<Arc<dyn Drive>> {
        self.0
            .iter()
            .map(|drive| Arc::new(drive.clone()) as Arc<dyn Drive>)
            .collect()
    }
}
