//! Previews a file through the real audio output, as the Preview button
//! does, printing where it is until it ends:
//! `cargo run -p burnarr-preview --example play -- <file> [seek seconds]`.
//! Halfway through it pauses for a second, then resumes.

use std::path::PathBuf;
use std::time::Duration;

use burnarr_preview::{PreviewState, Previewer, RodioPreviewer};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().expect("a file to preview"));
    let seek = args.next().and_then(|s| s.parse::<f64>().ok());
    let previewer = RodioPreviewer::new();
    let preview = match previewer.play(&path) {
        Ok(preview) => preview,
        Err(error) => {
            println!("can't preview: {error:?}");
            return;
        }
    };
    println!("length {:?}", preview.length());
    if let Some(seconds) = seek {
        preview.seek(Duration::from_secs_f64(seconds));
    }
    let mut paused_once = false;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let state = preview.state();
        println!("{state:?} at {:?}", preview.position());
        if !paused_once && preview.position() * 2 >= preview.length() {
            paused_once = true;
            preview.pause();
            std::thread::sleep(Duration::from_secs(1));
            println!("{:?} at {:?}", preview.state(), preview.position());
            preview.resume();
        }
        if !matches!(state, PreviewState::Playing | PreviewState::Paused) {
            break;
        }
    }
}
