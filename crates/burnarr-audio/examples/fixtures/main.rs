//! Makes the audio and projects the hardware burn checklist
//! (`docs/testing/hardware-burn-checklist.md`) burns.
//!
//! cargo run --release -p burnarr-audio --example fixtures [-- <folder>]
//!
//! Into `folder` (default `hardware-fixtures/` at the workspace root, which
//! git ignores):
//!
//! - `tone/`: one continuous 440 Hz tone cut into three 20-second tracks,
//!   the middle one a 48 kHz FLAC.
//! - `full-length/`: 79:53 of the tone in eight WAVs, plus a 5-second ninth
//!   track for the misfit (about 850 MB in all).
//! - `slow/`: 72 minutes of silence in eight 191,999 Hz FLACs, which take
//!   burnarr far longer to convert than the rest (about 3 MB in all).
//! - `tone gapless.burn`, `tone 2-second gaps.burn`, `full length.burn`,
//!   `full length misfit.burn` and `slow to convert.burn`.

mod projects;
mod sets;
mod write;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = match args.as_slice() {
        [] => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../hardware-fixtures"),
        [folder] if !folder.starts_with('-') => PathBuf::from(folder),
        _ => {
            eprintln!("usage: fixtures [folder]");
            std::process::exit(2);
        }
    };
    // Projects need an absolute path to make their tracks relative to.
    let root = std::path::absolute(&folder).expect("the output folder has a full path");
    std::fs::create_dir_all(&root).expect("can make the output folder");

    let mut written = BTreeSet::new();
    for fixture in &projects::fixtures() {
        for piece in &fixture.pieces {
            if written.insert(piece.file.clone()) {
                println!("{}", piece.file);
                write::write_piece(piece, &root).expect("can write the audio");
            }
        }
        println!("{}", fixture.file);
        projects::write_project(fixture, &root).expect("can write the project");
    }
    println!("done: {}", root.display());
}
