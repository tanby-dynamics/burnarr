//! The warning shown when an add skips files that aren't audio.

use std::path::PathBuf;

/// "5 files skipped: not audio (cover.jpg, notes.txt, scan.pdf and 2 more)."
/// Names at most three files; `None` when nothing was skipped.
pub fn skipped_message(skipped: &[PathBuf]) -> Option<String> {
    const NAMED: usize = 3;
    let count = skipped.len();
    if count == 0 {
        return None;
    }
    let names: Vec<String> = skipped
        .iter()
        .take(NAMED)
        .map(|path| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let mut named = names.join(", ");
    if count > NAMED {
        named.push_str(&format!(" and {} more", count - NAMED));
    }
    let files = if count == 1 { "file" } else { "files" };
    Some(format!("{count} {files} skipped: not audio ({named})."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(names: &[&str]) -> Option<String> {
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|name| PathBuf::from("D:/Music/Summer").join(name))
            .collect();
        skipped_message(&paths)
    }

    #[test]
    fn nothing_skipped_needs_no_warning() {
        assert_eq!(message(&[]), None);
    }

    #[test]
    fn one_file_is_singular() {
        assert_eq!(
            message(&["cover.jpg"]).as_deref(),
            Some("1 file skipped: not audio (cover.jpg).")
        );
    }

    #[test]
    fn up_to_three_files_are_all_named() {
        assert_eq!(
            message(&["cover.jpg", "notes.txt"]).as_deref(),
            Some("2 files skipped: not audio (cover.jpg, notes.txt).")
        );
        assert_eq!(
            message(&["cover.jpg", "notes.txt", "scan.pdf"]).as_deref(),
            Some("3 files skipped: not audio (cover.jpg, notes.txt, scan.pdf).")
        );
    }

    #[test]
    fn more_than_three_names_three_and_counts_the_rest() {
        assert_eq!(
            message(&["cover.jpg", "notes.txt", "scan.pdf", "a.cue", "b.log"]).as_deref(),
            Some("5 files skipped: not audio (cover.jpg, notes.txt, scan.pdf and 2 more).")
        );
    }
}
