//! Turning the drive's raw progress (LBAs) into what the Burn dialog shows.

use std::path::PathBuf;
use std::time::Duration;

use burnarr_burn::{Estimate, RateMeter, RawProgress, WritePart};
use burnarr_project::{DiscLayout, GapMode, Length, Project, ReadState, TrackInfo, layout};

/// Two tracks of 2 and 1 sectors, placed by `mode`.
fn two_tracks(mode: GapMode) -> DiscLayout {
    let mut project = Project::new();
    let ids = project.add(["a.wav", "b.wav"].map(PathBuf::from));
    for (id, samples) in ids.into_iter().zip([588 * 2, 588]) {
        project.set_read_state(
            id,
            ReadState::Ready(TrackInfo {
                title: None,
                artist: None,
                length: Length::new(samples, 44_100),
                channels: 2,
            }),
        );
    }
    project.set_gap_mode(mode);
    layout(&project)
}

#[test]
fn below_lba_0_is_the_lead_in() {
    let layout = two_tracks(GapMode::Gapless);
    assert_eq!(WritePart::at(&layout, -11_634), WritePart::LeadIn);
    // Track 1's pregap is written with the lead-in.
    assert_eq!(WritePart::at(&layout, -1), WritePart::LeadIn);
}

#[test]
fn inside_a_tracks_sectors_is_that_track() {
    let layout = two_tracks(GapMode::Gapless);
    let track = |number| WritePart::Track { number, of: 2 };
    assert_eq!(WritePart::at(&layout, 0), track(1));
    assert_eq!(WritePart::at(&layout, 1), track(1));
    assert_eq!(WritePart::at(&layout, 2), track(2));
}

#[test]
fn a_gap_is_written_as_part_of_the_track_after_it() {
    // Track 1 is LBA 0-1, its gap 2-151, track 2 152.
    let layout = two_tracks(GapMode::TwoSeconds);
    let track = |number| WritePart::Track { number, of: 2 };
    assert_eq!(WritePart::at(&layout, 1), track(1));
    assert_eq!(WritePart::at(&layout, 2), track(2));
    assert_eq!(WritePart::at(&layout, 152), track(2));
}

#[test]
fn past_the_last_track_is_the_lead_out() {
    assert_eq!(
        WritePart::at(&two_tracks(GapMode::Gapless), 3),
        WritePart::LeadOut
    );
    assert_eq!(
        WritePart::at(&two_tracks(GapMode::TwoSeconds), 153),
        WritePart::LeadOut
    );
}

#[test]
fn the_parts_read_as_the_dialogs_phase_labels() {
    assert_eq!(WritePart::LeadIn.to_string(), "Writing lead-in");
    assert_eq!(
        WritePart::Track { number: 4, of: 8 }.to_string(),
        "Writing track 4 of 8"
    );
    assert_eq!(WritePart::LeadOut.to_string(), "Writing lead-out");
}

/// A real burn's numbers (the IMAPI2 probe, #13): a 3-track, 4,500-sector
/// disc reported StartLba -11634 and SectorCount 22884.
fn real(last_written_lba: i64) -> RawProgress {
    RawProgress {
        start_lba: -11_634,
        sector_count: 22_884,
        last_written_lba,
    }
}

#[test]
fn the_fraction_done_counts_from_the_start_lba_over_the_whole_job() {
    assert_eq!(real(-11_634).fraction(), 0.0);
    assert_eq!(real(-11_634 + 5_721).fraction(), 0.25);
    assert_eq!(real(11_250).fraction(), 1.0);
}

#[test]
fn the_job_ends_at_its_last_sector() {
    // The job ends before LBA -11634 + 22884 = 11250; the probe's last
    // event reported 11249.
    assert!(!real(11_248).is_at_end());
    assert!(real(11_249).is_at_end());
}

/// The probe's events (logs/progress-run2.csv): every 0.5 s the drive wrote
/// 312 sectors, a little over 8x.
fn probe_events() -> Vec<(Duration, RawProgress)> {
    (0..10)
        .map(|i| {
            (
                Duration::from_millis(4_088 + 500 * i),
                real(-11_037 + 312 * i as i64),
            )
        })
        .collect()
}

#[test]
fn no_estimate_until_the_rate_has_been_measured() {
    let mut meter = RateMeter::default();
    assert_eq!(
        meter.observe(Duration::from_millis(3_576), real(-11_634)),
        None
    );
    // Half a second is too short to trust.
    assert_eq!(
        meter.observe(Duration::from_millis(4_087), real(-11_037)),
        None
    );
}

#[test]
fn the_speed_is_measured_from_the_lbas_written_not_the_drives_word() {
    let mut meter = RateMeter::default();
    let estimate = probe_events()
        .into_iter()
        .filter_map(|(t, p)| meter.observe(t, p))
        .last()
        .unwrap();
    // 624 sectors a second over 75 a second for 1x.
    assert_eq!(estimate.speed(), 8);
    // From LBA -8229 to the job's end at 11250 is 19,479 sectors: 31 s.
    assert_eq!(estimate.remaining().as_secs(), 31);
}

#[test]
fn the_rate_follows_the_last_few_seconds() {
    let mut meter = RateMeter::default();
    for (t, p) in probe_events() {
        meter.observe(t, p);
    }
    // The drive speeds up to 1,248 sectors a second (16x) for 6 s.
    let mut last = None;
    for i in 1..=12 {
        let t = Duration::from_millis(8_588 + 500 * i);
        last = meter.observe(t, real(-8_229 + 624 * i as i64));
    }
    assert_eq!(last.unwrap().speed(), 16);
}

#[test]
fn the_estimate_reads_as_the_footer_hint() {
    let at =
        |sectors_per_second, secs| Estimate::new(sectors_per_second, Duration::from_secs(secs));
    assert_eq!(
        at(3_600., 125).to_string(),
        "Writing at 48× · about 2 min left"
    );
    assert_eq!(
        at(624., 31).to_string(),
        "Writing at 8× · less than a minute left"
    );
    assert_eq!(at(300., 90).to_string(), "Writing at 4× · about 2 min left");
    assert_eq!(at(300., 60).to_string(), "Writing at 4× · about 1 min left");
}
