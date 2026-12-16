//! The burn job end to end against `FakeDrive`: convert every track into the
//! cache, then write it, reporting each phase.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use burnarr_burn::{
    BurnEvent, BurnHandle, BurnJob, BurnOptions, BurnSnapshot, DiscState, DriveError, Failure,
    FakeDrive, MARKER_FILE, WriteSpeed,
};
use burnarr_project::{GapMode, Length, Project, ReadState, TrackInfo};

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
            BurnEvent::Failed(failure) => format!("Failed: {failure:?}"),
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
    assert!(matches!(failure, Failure::Convert { track: 2, .. }));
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
        &dir.0.join("cache"),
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
    assert_eq!(events.last(), Some(&BurnEvent::Failed(Failure::Cancelled)));
    assert!(!events.contains(&BurnEvent::Preparing));
    assert!(drive.written().is_none());
    let cache = handle.cache_dir().expect("a cache");
    drop(handle);
    assert!(!cache.exists(), "the cache goes with the handle");
}

#[test]
fn stopping_while_converting_is_refused_once_the_drive_has_the_disc() {
    let dir = TempDir::new("stop-refused");
    let (project, _) = project(&dir.0, GapMode::Gapless, &LENGTHS);
    let drive = FakeDrive::new("E:", "Fake Writer");
    let snapshot = BurnSnapshot::new(&project).unwrap();
    let (events, held, release, sink) = holding_sink(|e| *e == BurnEvent::Preparing);
    let mut handle = BurnJob::start_in(
        &dir.0.join("cache"),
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
        &dir.0.join("cache"),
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
        *failure,
        Failure::Write(burnarr_burn::WriteFailure {
            disc: DiscState::Ruined,
            error: DriveError::Cancelled,
        })
    );
    assert!(failure.is_cancelled());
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
