//! The burn job end to end against `FakeDrive`: convert every track into the
//! cache, then write it, reporting each phase.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use burnarr_burn::cd_text::{self, PACK_LEN};
use burnarr_burn::{
    BurnEvent, BurnHandle, BurnJob, BurnOptions, BurnSnapshot, CacheRoot, DiscState, DiscStatus,
    Done, DriveError, Failed, Failure, FakeDrive, MARKER_FILE, Stage, TempSpace, WriteFailure,
    WriteSpeed,
};
use burnarr_project::{
    AlbumTitle, Artist, GapMode, Length, Project, ReadState, TrackInfo, TrackTitle,
};

/// Four seconds plus a little: the shortest a track may be is 4 s.
const FOUR_SECONDS: u64 = 4 * 44_100;

/// A folder of its own under the temp folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("burnarr-burn-{name}-{}", std::process::id()));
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

/// Track `n`'s audio: a ramp no other track shares, left and right differing,
/// so any sample out of place shows.
fn samples(n: usize, frames: u64) -> Vec<i16> {
    (0..frames)
        .flat_map(|i| {
            let left = ((n as u64 * 7_919 + i) % 30_000) as i16;
            [left, -left - 1]
        })
        .collect()
}

/// Writes a 44.1 kHz 16-bit stereo WAV.
fn write_wav(path: &Path, samples: &[i16]) {
    let data = samples.len() as u32 * 2;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&2u16.to_le_bytes()); // channels
    bytes.extend_from_slice(&44_100u32.to_le_bytes());
    bytes.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

fn bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// A project of WAV tracks of these lengths, read as the app would.
fn project(dir: &Path, mode: GapMode, frames: &[u64]) -> (Project, Vec<Vec<i16>>) {
    let mut project = Project::new();
    let mut audio = Vec::new();
    let paths: Vec<PathBuf> = frames
        .iter()
        .enumerate()
        .map(|(n, &len)| {
            let path = dir.join(format!("{:02} track.wav", n + 1));
            let track = samples(n, len);
            write_wav(&path, &track);
            audio.push(track);
            path
        })
        .collect();
    let ids = project.add(paths);
    for (&id, &len) in ids.iter().zip(frames) {
        project.set_read_state(
            id,
            ReadState::Ready(TrackInfo {
                title: None,
                artist: None,
                length: Length::new(len, 44_100),
                channels: 2,
            }),
        );
    }
    project.set_gap_mode(mode);
    (project, audio)
}

/// Collects the job's events.
fn sink() -> (
    Arc<Mutex<Vec<BurnEvent>>>,
    impl FnMut(BurnEvent) + Send + 'static,
) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    (events, move |event| log.lock().unwrap().push(event))
}

/// The phases the dialog would show, one entry per change.
fn phases(events: &[BurnEvent]) -> Vec<String> {
    let mut phases: Vec<String> = Vec::new();
    for event in events {
        let phase = match event {
            BurnEvent::Converting { track, of } => format!("Converting {track} of {of}"),
            BurnEvent::Preparing => "Preparing".into(),
            BurnEvent::Writing { part, .. } => part.to_string(),
            BurnEvent::Finishing => "Finishing".into(),
            BurnEvent::Done(done) => done.message(),
            BurnEvent::Failed(failed) => format!("Failed: {:?}", failed.failure),
        };
        if phases.last() != Some(&phase) {
            phases.push(phase);
        }
    }
    phases
}

/// Burns `project` to `drive` and waits for the job to end.
fn burn(cache: &Path, drive: &FakeDrive, project: &Project) -> (BurnHandle, Vec<BurnEvent>) {
    burn_with(cache, drive, project, BurnOptions::default())
}

/// [`burn`], at a chosen speed and eject setting.
fn burn_with(
    cache: &Path,
    drive: &FakeDrive,
    project: &Project,
    options: BurnOptions,
) -> (BurnHandle, Vec<BurnEvent>) {
    let snapshot = BurnSnapshot::new(project).expect("a burnable project");
    let (events, sink) = sink();
    let mut handle = BurnJob::start_in(cache, Arc::new(drive.clone()), snapshot, options, sink);
    handle.wait();
    let events = events.lock().unwrap().clone();
    (handle, events)
}

/// Lengths that leave part-sectors at every track end: 100, 300 and 5
/// samples past a whole number of sectors (4 s is exactly 300 sectors).
const LENGTHS: [u64; 3] = [FOUR_SECONDS + 100, FOUR_SECONDS + 300, FOUR_SECONDS + 5];

#[test]
fn a_gapless_burn_runs_every_phase_in_order() {
    let dir = TempDir::new("phases");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer").with_step(100);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        phases(&events),
        [
            "Converting 1 of 3",
            "Converting 2 of 3",
            "Converting 3 of 3",
            "Preparing",
            "Writing lead-in",
            "Writing track 1 of 3",
            "Writing track 2 of 3",
            "Writing track 3 of 3",
            "Writing lead-out",
            "Finishing",
            "3 tracks written on drive E:.",
        ]
    );
}

#[test]
fn the_writing_percentage_rises_from_0_to_1() {
    let dir = TempDir::new("percent");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer").with_step(1_000);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let fractions: Vec<f64> = events
        .iter()
        .filter_map(|e| match e {
            BurnEvent::Writing { fraction, .. } => Some(*fraction),
            _ => None,
        })
        .collect();
    assert_eq!(fractions.first(), Some(&0.0));
    assert!(fractions.windows(2).all(|w| w[0] <= w[1]));
    assert!(*fractions.last().unwrap() > 0.999);
}

#[test]
fn gapless_carries_each_tracks_leftover_samples_into_the_next_and_pads_only_the_last() {
    let dir = TempDir::new("gapless");
    let (project, audio) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    let written = drive.written().expect("the drive wrote");
    // The disc's audio is every sample in order, then silence to a sector.
    let mut disc = bytes(&audio.concat());
    disc.resize(disc.len().div_ceil(2352) * 2352, 0);
    // 100 samples left over, then 400, then 405 + silence: 300, 300 and 301
    // sectors.
    let sectors: Vec<usize> = written.tracks.iter().map(|t| t.len() / 2352).collect();
    assert_eq!(sectors, [300, 300, 301]);
    assert!(written.tracks.iter().all(|t| t.len() % 2352 == 0));
    assert_eq!(written.tracks.concat(), disc);
    // Track 2 opens with track 1's last 100 samples.
    assert_eq!(
        written.tracks[1][..400],
        bytes(&audio[0][audio[0].len() - 200..])[..]
    );
}

#[test]
fn two_second_gaps_pad_each_track_to_a_whole_sector() {
    let dir = TempDir::new("two-seconds");
    let (project, audio) = project(&dir.0, GapMode::TwoSeconds, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer").with_step(100);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let written = drive.written().expect("the drive wrote");
    assert_eq!(written.layout.gap_mode(), GapMode::TwoSeconds);
    for (track, source) in written.tracks.iter().zip(&audio) {
        let mut expected = bytes(source);
        expected.resize(expected.len().div_ceil(2352) * 2352, 0);
        assert_eq!(*track, expected);
    }
    // The gaps belong to the track after them; there's nothing else to see.
    assert_eq!(
        phases(&events)[4..],
        [
            "Writing lead-in",
            "Writing track 1 of 3",
            "Writing track 2 of 3",
            "Writing track 3 of 3",
            "Writing lead-out",
            "Finishing",
            "3 tracks written on drive E:.",
        ]
    );
}

#[test]
fn the_drive_gets_the_snapshots_layout() {
    let dir = TempDir::new("layout");
    let (project, _) = project(&dir.0, GapMode::TwoSeconds, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        drive.written().unwrap().layout,
        burnarr_project::layout(&project)
    );
}

#[test]
fn every_track_is_converted_into_the_cache_before_the_drive_is_touched() {
    let dir = TempDir::new("before");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (handle, _) = burn(&dir.0.join("cache"), &drive, &project);

    // The fake drive read the cache's files as the write began, so they
    // were complete by then; and they're in this burn's own folder.
    let cache = handle.cache_dir().expect("a cache");
    assert!(cache.starts_with(dir.0.join("cache")));
    let files: Vec<PathBuf> = drive.written().unwrap().files;
    assert_eq!(files.len(), 3);
    assert!(files.iter().all(|f| f.starts_with(&cache)));
}

#[test]
fn the_cache_lives_until_the_handle_is_dropped() {
    let dir = TempDir::new("lifetime");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (handle, _) = burn(&dir.0.join("cache"), &drive, &project);
    let cache = handle.cache_dir().unwrap();
    assert!(cache.join("01.pcm").exists(), "kept after the burn");

    drop(handle);
    assert!(!cache.exists(), "deleted with the handle");
}

#[test]
fn each_burn_has_its_own_cache() {
    let dir = TempDir::new("own-cache");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (first, _) = burn(&dir.0.join("cache"), &drive, &project);
    let (second, _) = burn(&dir.0.join("cache"), &drive, &project);

    assert_ne!(first.cache_dir(), second.cache_dir());
}

#[test]
fn a_track_that_cant_be_read_fails_the_burn_before_the_drive_is_touched() {
    let dir = TempDir::new("missing");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    std::fs::remove_file(dir.0.join("02 track.wav")).unwrap();
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let Some(BurnEvent::Failed(failure)) = events.last() else {
        panic!("the burn failed: {events:?}");
    };
    assert!(matches!(failure.failure, Failure::Convert { track: 2, .. }));
    assert_eq!(failure.disc(), DiscState::Untouched);
    assert!(drive.written().is_none());
}

#[test]
fn a_drive_failure_mid_write_ruins_the_disc() {
    let dir = TempDir::new("ruined");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .failing_at(400, DriveError::WriteError);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let Some(BurnEvent::Failed(failure)) = events.last() else {
        panic!("the burn failed: {events:?}");
    };
    assert_eq!(failure.disc(), DiscState::Ruined);
    assert!(phases(&events).contains(&"Writing track 2 of 3".to_owned()));
}

#[test]
fn the_summary_names_the_tracks_used_time_and_gap_mode() {
    let dir = TempDir::new("summary");
    let (gapless, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    // 150 pregap + 901 sectors = 14.01 s, rounded up; with gaps, 150 +
    // 3 × 301 + 2 × 150 = 18.04 s.
    assert_eq!(
        BurnSnapshot::new(&gapless).unwrap().summary(),
        "3 TRK · 00:15 · GAPLESS"
    );
    let (gaps, _) = project(&dir.0, GapMode::TwoSeconds, &LENGTHS);
    assert_eq!(
        BurnSnapshot::new(&gaps).unwrap().summary(),
        "3 TRK · 00:19 · 2-SECOND GAPS"
    );
}

#[test]
fn a_project_that_cant_burn_has_no_snapshot() {
    assert!(BurnSnapshot::new(&Project::new()).is_err());
}

#[test]
fn the_drive_writes_at_the_chosen_speed() {
    let dir = TempDir::new("speed");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let options = BurnOptions {
        speed: WriteSpeed::SectorsPerSecond(600),
        eject: false,
        ..BurnOptions::default()
    };

    burn_with(&dir.0.join("cache"), &drive, &project, options);

    assert_eq!(
        drive.written().unwrap().speed,
        WriteSpeed::SectorsPerSecond(600)
    );
}

#[test]
fn by_default_the_drive_writes_at_max_and_ejects_after_success() {
    let dir = TempDir::new("eject");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert!(matches!(events.last(), Some(BurnEvent::Done(_))));
    assert_eq!(drive.written().unwrap().speed, WriteSpeed::Max);
    assert_eq!(drive.ejects(), 1);
}

#[test]
fn eject_unticked_leaves_the_disc_in() {
    let dir = TempDir::new("no-eject");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let options = BurnOptions {
        eject: false,
        ..BurnOptions::default()
    };

    burn_with(&dir.0.join("cache"), &drive, &project, options);

    assert_eq!(drive.ejects(), 0);
}

#[test]
fn a_failed_burn_never_ejects() {
    let dir = TempDir::new("fail-no-eject");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .failing_at(400, DriveError::WriteError);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert!(matches!(events.last(), Some(BurnEvent::Failed(_))));
    assert_eq!(drive.ejects(), 0);
}

type Log = Arc<Mutex<Vec<BurnEvent>>>;

/// A sink that holds the burn's thread at the first event `at` picks, until
/// the returned sender sends (or is dropped). The first receiver hears when
/// the thread is held.
fn holding_sink(
    at: fn(&BurnEvent) -> bool,
) -> (
    Log,
    Receiver<()>,
    Sender<()>,
    impl FnMut(BurnEvent) + Send + 'static,
) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let (held_tx, held) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    let mut holding = true;
    let sink = move |event: BurnEvent| {
        let hold = holding && at(&event);
        log.lock().unwrap().push(event);
        if hold {
            holding = false;
            held_tx.send(()).ok();
            release_rx.recv().ok();
        }
    };
    (events, held, release, sink)
}

#[test]
fn stopping_while_converting_ends_before_the_drive_is_touched() {
    let dir = TempDir::new("stop-converting");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let snapshot = BurnSnapshot::new(&project).unwrap();
    let (events, held, release, sink) =
        holding_sink(|e| matches!(e, BurnEvent::Converting { track: 2, .. }));
    let mut handle = BurnJob::start_in(
        dir.0.join("cache"),
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        sink,
    );
    held.recv().unwrap();

    assert!(handle.stop_converting(), "still converting");
    release.send(()).unwrap();
    handle.wait();

    let events = events.lock().unwrap().clone();
    let Some(BurnEvent::Failed(failed)) = events.last() else {
        panic!("the burn failed: {events:?}");
    };
    assert_eq!(failed.failure, Failure::Cancelled);
    assert!(!events.contains(&BurnEvent::Preparing));
    assert!(drive.written().is_none());
    let cache = handle.cache_dir().expect("a cache");
    drop(handle);
    assert!(!cache.exists(), "the cache goes with the handle");
}

/// Burns to a drive that's unplugged when the burn reaches the event `at`
/// picks, and returns how the burn ended.
fn unplugged_at(name: &str, at: fn(&BurnEvent) -> bool) -> (FakeDrive, Failed) {
    let dir = TempDir::new(name);
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let (events, held, release, sink) = holding_sink(at);
    let mut handle = BurnJob::start_in(
        dir.0.join("cache"),
        Arc::new(drive.clone()),
        BurnSnapshot::new(&project).unwrap(),
        BurnOptions::default(),
        sink,
    );
    held.recv().unwrap();
    drive.unplug();
    release.send(()).unwrap();
    handle.wait();
    let events = events.lock().unwrap().clone();
    (drive, failed(&events))
}

#[test]
fn a_drive_unplugged_while_converting_fails_untouched_as_disconnected() {
    let (drive, failed) = unplugged_at("unplug-converting", |e| {
        matches!(e, BurnEvent::Converting { track: 2, .. })
    });

    assert_eq!(failed.failure, untouched(DriveError::Disconnected));
    assert_eq!(failed.title(), "Burn stopped · the disc wasn't touched");
    assert_eq!(
        failed.body(),
        "Drive E: was disconnected. Reconnect it and try again."
    );
    assert!(drive.written().is_none());
}

#[test]
fn a_drive_unplugged_while_preparing_fails_untouched_as_disconnected() {
    let (drive, failed) = unplugged_at("unplug-preparing", |e| *e == BurnEvent::Preparing);

    assert_eq!(failed.failure, untouched(DriveError::Disconnected));
    assert!(drive.written().is_none());
}

#[test]
fn stopping_while_converting_is_refused_once_the_drive_has_the_disc() {
    let dir = TempDir::new("stop-refused");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let snapshot = BurnSnapshot::new(&project).unwrap();
    let (events, held, release, sink) = holding_sink(|e| *e == BurnEvent::Preparing);
    let mut handle = BurnJob::start_in(
        dir.0.join("cache"),
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        sink,
    );
    held.recv().unwrap();

    assert!(!handle.stop_converting(), "past converting");
    release.send(()).unwrap();
    handle.wait();

    let events = events.lock().unwrap().clone();
    assert!(matches!(events.last(), Some(BurnEvent::Done(_))));
}

#[test]
fn cancelling_while_writing_stops_the_slow_drive_at_its_next_progress_event() {
    let dir = TempDir::new("cancel-writing");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    // Slow enough that the burn is still writing when the cancel lands.
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .with_delay(std::time::Duration::from_millis(20));
    let snapshot = BurnSnapshot::new(&project).unwrap();
    let (events, held, release, sink) = holding_sink(|e| matches!(e, BurnEvent::Writing { .. }));
    let mut handle = BurnJob::start_in(
        dir.0.join("cache"),
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        sink,
    );
    held.recv().unwrap();

    handle.cancel();
    release.send(()).unwrap();
    handle.wait();

    let events = events.lock().unwrap().clone();
    let writes = events
        .iter()
        .filter(|e| matches!(e, BurnEvent::Writing { .. }))
        .count();
    assert_eq!(writes, 1, "no progress after the cancel: {events:?}");
    let Some(BurnEvent::Failed(failure)) = events.last() else {
        panic!("the burn failed: {events:?}");
    };
    assert_eq!(
        failure.failure,
        Failure::Write(WriteFailure {
            disc: DiscState::Ruined,
            error: DriveError::Cancelled,
        })
    );
    assert!(failure.is_cancelled());
}

/// The failure a burn ended on.
fn failed(events: &[BurnEvent]) -> Failed {
    match events.last() {
        Some(BurnEvent::Failed(failed)) => failed.clone(),
        _ => panic!("the burn failed: {events:?}"),
    }
}

fn untouched(error: DriveError) -> Failure {
    Failure::Write(WriteFailure {
        disc: DiscState::Untouched,
        error,
    })
}

/// Burns with the cache root's volume pretending to have `free` bytes.
fn burn_with_free_space(
    cache: &Path,
    drive: &FakeDrive,
    project: &Project,
    free: u64,
) -> Vec<BurnEvent> {
    let snapshot = BurnSnapshot::new(project).unwrap();
    let (events, sink) = sink();
    let root = CacheRoot::new(cache).with_free_space(free);
    let mut handle = BurnJob::start_in(
        root,
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        sink,
    );
    handle.wait();
    events.lock().unwrap().clone()
}

#[test]
fn too_little_temp_space_fails_before_converting() {
    let dir = TempDir::new("temp-space");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let events = burn_with_free_space(&dir.0.join("cache"), &drive, &project, 1_000_000);

    // 300 + 300 + 301 sectors of 2,352 bytes.
    let failed = failed(&events);
    let Failure::TempSpace(TempSpace { needs, free, .. }) = failed.failure else {
        panic!("expected TempSpace, got {failed:?}");
    };
    assert_eq!((needs, free), (2_119_152, 1_000_000));
    assert_eq!(failed.disc(), DiscState::Untouched);
    assert_eq!(events.len(), 1, "nothing converted: {events:?}");
    assert!(drive.written().is_none());
}

#[test]
fn exactly_enough_temp_space_burns() {
    let dir = TempDir::new("temp-space-enough");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    let events = burn_with_free_space(&dir.0.join("cache"), &drive, &project, 2_119_152);

    assert!(matches!(events.last(), Some(BurnEvent::Done(_))));
}

#[test]
fn a_track_that_cant_be_converted_is_named_by_its_file() {
    let dir = TempDir::new("convert-name");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    std::fs::remove_file(dir.0.join("02 track.wav")).unwrap();
    let drive = FakeDrive::new("E:", "Fake Writer");

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let failed = failed(&events);
    assert_eq!(
        failed.body(),
        "Couldn't read track 2, 02 track.wav: the file is missing. \
         Find it or remove the track, then burn again."
    );
    assert!(!failed.can_try_again());
}

#[test]
fn the_fit_is_checked_again_in_preparing() {
    let dir = TempDir::new("refit");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    // Setup saw a disc that fitted; the one in the drive now holds 250
    // sectors with the pregap, and the project needs 150 + 901.
    let drive = FakeDrive::new("E:", "Fake Writer").with_free_sectors(100);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert!(events.contains(&BurnEvent::Preparing));
    assert_eq!(
        failed(&events).failure,
        untouched(DriveError::DoesNotFit {
            holds: 250,
            needs: 1_051,
        })
    );
    assert!(drive.written().is_none());
}

#[test]
fn a_disc_swapped_since_setup_fails_untouched_in_preparing() {
    let dir = TempDir::new("swapped");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer").with_statuses([DiscStatus::NotBlank]);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let failed = failed(&events);
    assert_eq!(failed.failure, untouched(DriveError::NotBlank));
    assert_eq!(
        failed.body(),
        "The disc in drive E: isn't blank. Insert a blank CD-R and try again."
    );
    assert!(drive.written().is_none());
}

#[test]
fn a_drive_that_refuses_before_writing_leaves_the_disc_untouched() {
    let dir = TempDir::new("refused");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .failing_before_writing(DriveError::Unknown(0xC0AA_0301));

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let failed = failed(&events);
    assert_eq!(failed.title(), "Burn stopped · the disc wasn't touched");
    assert_eq!(
        failed.body(),
        "The drive reported an error Burnarr doesn't recognise (0xC0AA0301). \
         Check the drive and disc, then try again."
    );
}

#[test]
fn a_disc_ruined_mid_program_names_the_percentage_last_shown() {
    let dir = TempDir::new("ruined-percent");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    // The job is 11,634 lead-in + 901 + 6,750 lead-out = 19,285 sectors.
    // Its last progress before LBA 400 is at 366: 12,000 written, 62%.
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .failing_at(400, DriveError::Underrun);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let failed = failed(&events);
    assert_eq!(failed.at, Stage::Percent(62));
    assert_eq!(
        failed.title(),
        "Burn failed at 62% · this CD-R can't be used"
    );
    assert_eq!(
        failed.body(),
        "The drive ran out of audio to write (buffer underrun). \
         Try a slower write speed or another disc."
    );
}

#[test]
fn a_disc_ruined_in_the_lead_in_says_so() {
    let dir = TempDir::new("ruined-lead-in");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .failing_at(-5_000, DriveError::WriteError);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        failed(&events).title(),
        "Burn failed while writing the lead-in · this CD-R can't be used"
    );
}

#[test]
fn a_disc_ruined_while_finishing_says_so() {
    let dir = TempDir::new("ruined-finishing");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(1_000)
        .failing_while_finishing(DriveError::Disconnected);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let failed = failed(&events);
    assert!(events.contains(&BurnEvent::Finishing));
    assert_eq!(
        failed.title(),
        "Burn failed while finishing · this CD-R can't be used"
    );
    assert_eq!(
        failed.body(),
        "Drive E: was disconnected while writing. Reconnect it and use a new blank CD-R."
    );
}

#[test]
fn a_ruined_cd_rw_needs_erasing() {
    let dir = TempDir::new("ruined-rw");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_statuses([DiscStatus::Ready { rewritable: true }])
        .with_step(100)
        .failing_at(400, DriveError::WriteError);

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        failed(&events).title(),
        "Burn failed at 62% · this CD-RW needs erasing before it can be reused"
    );
}

#[test]
fn try_again_reuses_the_converted_cache_and_starts_at_preparing() {
    let dir = TempDir::new("try-again");
    let (project, audio) = project(&dir.0, GapMode::TwoSeconds, &LENGTHS);
    let empty = FakeDrive::new("E:", "Fake Writer").failing_before_writing(DriveError::NoDisc);
    let (first, events) = burn(&dir.0.join("cache"), &empty, &project);
    assert!(failed(&events).can_try_again());
    assert!(first.is_converted());
    let cache = first.cache_dir().unwrap();
    // The sources go: only the cache can burn now.
    for n in 1..=3 {
        std::fs::remove_file(dir.0.join(format!("{n:02} track.wav"))).unwrap();
    }

    let ready = FakeDrive::new("F:", "Other Writer");
    let (events, sink) = sink();
    let mut again = first.try_again(Arc::new(ready.clone()), BurnOptions::default(), sink);
    again.wait();

    let events = events.lock().unwrap().clone();
    assert_eq!(
        phases(&events).first().map(String::as_str),
        Some("Preparing")
    );
    assert!(matches!(events.last(), Some(BurnEvent::Done(_))));
    assert_eq!(again.cache_dir(), Some(cache.clone()));
    let written = ready.written().unwrap();
    for (track, source) in written.tracks.iter().zip(&audio) {
        let mut expected = bytes(source);
        expected.resize(expected.len().div_ceil(2352) * 2352, 0);
        assert_eq!(*track, expected);
    }
    drop(again);
    assert!(!cache.exists(), "the cache goes with the last handle");
}

/// The interrupted-burn markers under `root`: the drive letter in each.
fn markers(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .map(|dirs| {
            dirs.flatten()
                .filter_map(|d| std::fs::read_to_string(d.path().join(MARKER_FILE)).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Burns, noting at each event the markers under the cache root.
fn burn_noting_markers(
    cache: &Path,
    drive: &FakeDrive,
    project: &Project,
) -> (BurnHandle, Vec<(BurnEvent, Vec<String>)>) {
    let snapshot = BurnSnapshot::new(project).expect("a burnable project");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, root) = (seen.clone(), cache.to_owned());
    let mut handle = BurnJob::start_in(
        cache,
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        move |event| log.lock().unwrap().push((event, markers(&root))),
    );
    handle.wait();
    let seen = seen.lock().unwrap().clone();
    (handle, seen)
}

#[test]
fn the_drives_letter_is_marked_while_it_has_the_disc_and_unmarked_after() {
    let dir = TempDir::new("marker");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("G:", "Fake Writer").with_step(1_000);
    let cache = dir.0.join("cache");

    let (handle, seen) = burn_noting_markers(&cache, &drive, &project);

    for (event, marked) in &seen {
        let expected: &[&str] = match event {
            BurnEvent::Converting { .. } | BurnEvent::Done(_) => &[],
            _ => &["G:"],
        };
        assert_eq!(marked, expected, "at {event:?}");
    }
    assert!(handle.cache_dir().unwrap().exists(), "the cache stays");
    assert!(markers(&cache).is_empty());
}

#[test]
fn a_failed_write_is_unmarked_too() {
    let dir = TempDir::new("marker-failed");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(100)
        .failing_at(400, DriveError::WriteError);
    let cache = dir.0.join("cache");

    let (_handle, seen) = burn_noting_markers(&cache, &drive, &project);

    let (last, marked) = seen.last().unwrap();
    assert!(matches!(last, BurnEvent::Failed(_)));
    assert!(marked.is_empty());
}

#[test]
fn writing_carries_the_measured_speed_and_time_left_once_measured() {
    let dir = TempDir::new("estimate");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    // 1,500 sectors every 0.1 s: 15,000 a second, 200x.
    let drive = FakeDrive::new("E:", "Fake Writer")
        .with_step(1_500)
        .with_delay(std::time::Duration::from_millis(100));

    let (_handle, events) = burn(&dir.0.join("cache"), &drive, &project);

    let estimates: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            BurnEvent::Writing { estimate, .. } => Some(*estimate),
            _ => None,
        })
        .collect();
    assert_eq!(estimates.first(), Some(&None), "nothing measured yet");
    let last = estimates
        .iter()
        .rev()
        .find_map(|e| *e)
        .expect("an estimate");
    // Sleeping can overrun, so the drive is never faster than scripted.
    assert!((100..=200).contains(&last.speed()), "{}", last.speed());
    assert!(last.remaining() < std::time::Duration::from_secs(1));
}

#[test]
fn a_session_ending_mid_write_cancels_and_the_handle_lets_go_without_waiting() {
    let dir = TempDir::new("session-end");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer").with_step(100);
    let snapshot = BurnSnapshot::new(&project).unwrap();
    let (events, held, release, sink) = holding_sink(|e| matches!(e, BurnEvent::Writing { .. }));
    let handle = BurnJob::start_in(
        dir.0.join("cache"),
        Arc::new(drive.clone()),
        snapshot,
        BurnOptions::default(),
        sink,
    );
    held.recv().unwrap();
    let ending = handle.session_end();

    ending.end();
    // The burn's thread is still held: a handle that waited would hang here.
    drop(handle);

    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !matches!(events.lock().unwrap().last(), Some(BurnEvent::Failed(_))) {
        assert!(std::time::Instant::now() < deadline, "the burn never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(failed(&events.lock().unwrap()).is_cancelled());
}

/// `project`, with an Album title.
fn titled(dir: &Path, title: &str) -> Project {
    let (mut project, _) = project(dir, GapMode::Gapless, &LENGTHS);
    project.set_album_title(AlbumTitle::parse(title).unwrap());
    project
}

#[test]
fn the_album_title_is_written_as_cd_text() {
    let dir = TempDir::new("cd-text");
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(
        &dir.0.join("cache"),
        &drive,
        &titled(&dir.0, "Road Trip '26"),
    );

    let written = drive.written().expect("the drive wrote");
    let packs = written.cd_text.expect("CD-Text").packs().concat();
    assert_eq!(cd_text::read(&packs).album.title, "Road Trip '26");
    // The size information's last track: one for each track burned.
    let size_information = packs.chunks(PACK_LEN).find(|p| p[0] == 0x8F).unwrap();
    assert_eq!(size_information[6], 3);
}

#[test]
fn untagged_tracks_alone_write_no_cd_text() {
    let dir = TempDir::new("no-cd-text");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(drive.written().expect("the drive wrote").cd_text, None);
}

/// What reading track `n` of [`LENGTHS`] found, with these tags.
fn tagged(n: usize, title: Option<&str>, artist: Option<&str>) -> ReadState {
    ReadState::Ready(TrackInfo {
        title: title.map(str::to_owned),
        artist: artist.map(str::to_owned),
        length: Length::new(LENGTHS[n], 44_100),
        channels: 2,
    })
}

/// The CD-Text `drive` was asked to write: the album's title and artist,
/// then each track's.
fn text_written(drive: &FakeDrive) -> Vec<(String, String)> {
    let text = drive.written().expect("the drive wrote").cd_text;
    let disc = cd_text::read(&text.expect("CD-Text").packs().concat());
    std::iter::once(disc.album)
        .chain(disc.tracks)
        .map(|names| (names.title, names.artist))
        .collect()
}

/// A title and artist as [`text_written`] gives them.
fn names(title: &str, artist: &str) -> (String, String) {
    (title.to_owned(), artist.to_owned())
}

#[test]
fn tagged_tracks_are_written_as_cd_text_without_an_album_title() {
    let dir = TempDir::new("tagged");
    let (mut project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let ids: Vec<_> = project.tracks().iter().map(|t| t.id()).collect();
    project.set_read_state(ids[0], tagged(0, Some("Closer"), Some("Mia")));
    project.set_read_state(ids[1], tagged(1, None, Some("Señor Müller")));
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    // A title from the file's name drops the extension.
    assert_eq!(
        text_written(&drive),
        [
            names("", ""),
            names("Closer", "Mia"),
            names("02 track", "Señor Müller"),
            names("03 track", ""),
        ]
    );
}

#[test]
fn typed_titles_and_artists_are_written_over_the_tags() {
    let dir = TempDir::new("typed");
    let (mut project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let ids: Vec<_> = project.tracks().iter().map(|t| t.id()).collect();
    for (n, &id) in ids.iter().enumerate() {
        project.set_read_state(id, tagged(n, Some("Tag title"), Some("Tag artist")));
    }
    project.set_track_title(ids[0], TrackTitle::parse("Closer").unwrap());
    project.set_track_artist(ids[1], Artist::parse("Mia").unwrap());
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        text_written(&drive),
        [
            names("", ""),
            names("Closer", "Tag artist"),
            names("Tag title", "Mia"),
            names("Tag title", "Tag artist"),
        ]
    );
}

#[test]
fn the_album_artist_is_written_for_each_track_without_its_own() {
    let dir = TempDir::new("album-artist");
    let (mut project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let second = project.tracks()[1].id();
    project.set_read_state(second, tagged(1, None, Some("Mia")));
    project.set_album_artist(Artist::parse("Various").unwrap());
    let drive = FakeDrive::new("E:", "Fake Writer");

    burn(&dir.0.join("cache"), &drive, &project);

    assert_eq!(
        text_written(&drive),
        [
            names("", "Various"),
            names("01 track", "Various"),
            names("02 track", "Mia"),
            names("03 track", "Various"),
        ]
    );
}

#[test]
fn with_write_cd_text_unticked_none_is_written_and_none_is_missed() {
    let dir = TempDir::new("unticked");
    let drive = FakeDrive::new("E:", "Fake Writer");
    let options = BurnOptions {
        cd_text: false,
        ..BurnOptions::default()
    };

    let (_handle, events) = burn_with(
        &dir.0.join("cache"),
        &drive,
        &titled(&dir.0, "Road Trip '26"),
        options,
    );

    assert_eq!(drive.written().expect("the drive wrote").cd_text, None);
    let Some(BurnEvent::Done(done)) = events.last() else {
        panic!("the burn finished: {events:?}");
    };
    assert_eq!(done.note(), None);
}

#[test]
fn trying_again_can_leave_cd_text_out() {
    let dir = TempDir::new("retry-unticked");
    let fails = FakeDrive::new("E:", "Fails").failing_before_writing(DriveError::Busy);
    let (handle, _) = burn(
        &dir.0.join("cache"),
        &fails,
        &titled(&dir.0, "Road Trip '26"),
    );
    let drive = FakeDrive::new("F:", "Fake Writer");
    let options = BurnOptions {
        cd_text: false,
        ..BurnOptions::default()
    };

    handle
        .try_again(Arc::new(drive.clone()), options, |_| {})
        .wait();

    assert_eq!(drive.written().expect("the drive wrote").cd_text, None);
}

/// Burns `project` to `drive` and returns how the finished burn ended.
fn done(dir: &TempDir, drive: &FakeDrive, project: &Project) -> Done {
    let (_handle, events) = burn(&dir.0.join("cache"), drive, project);
    match events.last() {
        Some(BurnEvent::Done(done)) => done.clone(),
        _ => panic!("the burn finished: {events:?}"),
    }
}

#[test]
fn a_drive_that_cant_write_cd_text_burns_all_the_same_and_the_loss_is_reported() {
    let dir = TempDir::new("pq-only");
    let drive = FakeDrive::new("E:", "P and Q only").without_cd_text();

    let done = done(&dir, &drive, &titled(&dir.0, "Road Trip '26"));

    assert_eq!(drive.written().expect("the drive wrote").cd_text, None);
    assert_eq!(
        done.note(),
        Some("The titles and artists couldn't be written to the disc")
    );
}

#[test]
fn cd_text_lost_on_the_way_to_the_disc_is_reported_too() {
    let dir = TempDir::new("lost-cd-text");
    let drive = FakeDrive::new("E:", "Fake Writer").losing_cd_text();

    let done = done(&dir, &drive, &titled(&dir.0, "Road Trip '26"));

    assert_eq!(drive.written().expect("the drive wrote").cd_text, None);
    assert_eq!(done.message(), "3 tracks written on drive E:.");
    assert_eq!(
        done.note(),
        Some("The titles and artists couldn't be written to the disc")
    );
}

#[test]
fn a_burn_with_its_title_written_or_with_none_to_write_has_no_note() {
    let dir = TempDir::new("no-note");
    let titled = titled(&dir.0, "Road Trip '26");
    let (untitled, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);

    let takes = FakeDrive::new("E:", "Fake Writer");
    assert_eq!(done(&dir, &takes, &titled).note(), None);
    let pq_only = FakeDrive::new("E:", "P and Q only").without_cd_text();
    assert_eq!(done(&dir, &pq_only, &untitled).note(), None);
}
