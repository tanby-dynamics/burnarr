//! The ready-made `.burn` projects the checklist opens.

use std::io;
use std::path::Path;

use burnarr_project::{GapMode, Project};

use crate::sets::{Piece, full_length_set, misfit_set, slow_set, tone_set};

/// A `.burn` project made of a set's pieces.
pub struct Fixture {
    /// The `.burn` file's name in the output folder.
    pub file: &'static str,
    pub gap_mode: GapMode,
    pub pieces: Vec<Piece>,
}

/// The checklist's projects: the tone gapless and with 2-second gaps, the
/// full-length burn, the misfit, and the one that's slow to convert.
pub fn fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            file: "tone gapless.burn",
            gap_mode: GapMode::Gapless,
            pieces: tone_set(),
        },
        Fixture {
            file: "tone 2-second gaps.burn",
            gap_mode: GapMode::TwoSeconds,
            pieces: tone_set(),
        },
        Fixture {
            file: "full length.burn",
            gap_mode: GapMode::Gapless,
            pieces: full_length_set(),
        },
        Fixture {
            file: "full length misfit.burn",
            gap_mode: GapMode::Gapless,
            pieces: misfit_set(),
        },
        Fixture {
            file: "slow to convert.burn",
            gap_mode: GapMode::Gapless,
            pieces: slow_set(),
        },
    ]
}

/// Writes `fixture`'s `.burn` file into `root` (an absolute path), its
/// tracks relative to it, the way burnarr saves.
pub fn write_project(fixture: &Fixture, root: &Path) -> io::Result<()> {
    let mut project = Project::new();
    project.set_gap_mode(fixture.gap_mode);
    project.add(fixture.pieces.iter().map(|p| root.join(&p.file)));
    let file = root.join(fixture.file);
    std::fs::write(&file, project.to_burn(&file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_project_for_each_burn_the_checklist_starts() {
        let all: Vec<_> = fixtures()
            .into_iter()
            .map(|f| (f.file, f.gap_mode, f.pieces))
            .collect();
        assert_eq!(
            all,
            [
                ("tone gapless.burn", GapMode::Gapless, tone_set()),
                ("tone 2-second gaps.burn", GapMode::TwoSeconds, tone_set()),
                ("full length.burn", GapMode::Gapless, full_length_set()),
                ("full length misfit.burn", GapMode::Gapless, misfit_set()),
                ("slow to convert.burn", GapMode::Gapless, slow_set()),
            ]
        );
    }

    #[test]
    fn a_written_project_opens_with_its_tracks_in_order_and_its_gap_mode() {
        let root =
            std::env::temp_dir().join(format!("burnarr-fixtures-project-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let fixture = Fixture {
            file: "two.burn",
            gap_mode: GapMode::TwoSeconds,
            pieces: tone_set(),
        };
        write_project(&fixture, &root).unwrap();
        let file = root.join("two.burn");
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        let project = Project::from_burn(&text, &file).unwrap();
        assert_eq!(project.gap_mode(), GapMode::TwoSeconds);
        let paths: Vec<_> = project
            .tracks()
            .iter()
            .map(|t| t.path().to_owned())
            .collect();
        assert_eq!(
            paths,
            [
                root.join("tone/01 tone.wav"),
                root.join("tone/02 tone 48k.flac"),
                root.join("tone/03 tone.wav"),
            ]
        );
        // Relative, so the folder can be moved or copied to another machine.
        assert!(text.contains("\"tone/01 tone.wav\"") || text.contains(r#""tone\\01 tone.wav""#));
    }
}
