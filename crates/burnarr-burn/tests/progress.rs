//! Turning the drive's raw progress (LBAs) into what the Burn dialog shows.

use std::path::PathBuf;

use burnarr_burn::{RawProgress, WritePart};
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
