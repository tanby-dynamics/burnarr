//! Converting every track into the cache: one file of raw CD audio
//! (16-bit little-endian, left then right) per track, in whole sectors, laid
//! out exactly as `layout()` placed it.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use burnarr_audio::{CdAudio, ConvertError};
use burnarr_project::SAMPLES_PER_SECTOR;

use crate::cache::Cache;
use crate::drive::Cancel;
use crate::snapshot::BurnSnapshot;

/// Why converting stopped.
pub(crate) enum Stop {
    /// A track (1-based) couldn't be read.
    Track(usize, ConvertError),
    /// The cache couldn't be written.
    Cache(io::ErrorKind),
    Cancelled,
}

/// Writes each track's file. In gapless mode the samples past a track's last
/// whole sector open the next track's file; every other track end, and the
/// last track's, is padded with silence. `on_track` hears each track
/// (1-based) as it starts.
pub(crate) fn convert_tracks(
    snapshot: &BurnSnapshot,
    cache: &Cache,
    cancel: &Cancel,
    mut on_track: impl FnMut(usize),
) -> Result<Vec<PathBuf>, Stop> {
    let mut files = Vec::new();
    // Interleaved samples carried from the previous track.
    let mut carried: Vec<i16> = Vec::new();
    for (ix, (track, place)) in snapshot
        .tracks()
        .iter()
        .zip(snapshot.layout().tracks())
        .enumerate()
    {
        let number = ix + 1;
        on_track(number);
        let file = cache.track_file(number);
        let out = File::create(&file).map_err(|e| Stop::Cache(e.kind()))?;
        let mut out = Writer::new(out, place.sectors() * SAMPLES_PER_SECTOR * 2);
        out.push(&carried).map_err(|e| Stop::Cache(e.kind()))?;
        // Exactly the samples `layout()` counted, padded or cut if the
        // decoder disagrees by a few.
        let mut wanted = track.cd_samples * 2;
        let mut audio = CdAudio::open(&track.path).map_err(|e| Stop::Track(number, e))?;
        while wanted > 0 {
            if cancel.is_set() {
                return Err(Stop::Cancelled);
            }
            let Some(block) = audio.next_block().map_err(|e| Stop::Track(number, e))? else {
                break;
            };
            let take = block.len().min(wanted as usize);
            out.push(&block[..take])
                .map_err(|e| Stop::Cache(e.kind()))?;
            wanted -= take as u64;
        }
        out.push(&vec![0; wanted as usize])
            .map_err(|e| Stop::Cache(e.kind()))?;
        carried = out.finish().map_err(|e| Stop::Cache(e.kind()))?;
        files.push(file);
    }
    Ok(files)
}

/// Writes up to a fixed number of samples to a file, keeping any past that
/// for the next track.
struct Writer {
    out: BufWriter<File>,
    room: u64,
    over: Vec<i16>,
}

impl Writer {
    fn new(file: File, samples: u64) -> Self {
        Self {
            out: BufWriter::new(file),
            room: samples,
            over: Vec::new(),
        }
    }

    fn push(&mut self, samples: &[i16]) -> io::Result<()> {
        let fits = samples.len().min(self.room as usize);
        let mut bytes = Vec::with_capacity(fits * 2);
        for sample in &samples[..fits] {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        self.out.write_all(&bytes)?;
        self.room -= fits as u64;
        self.over.extend_from_slice(&samples[fits..]);
        Ok(())
    }

    /// Pads the file with silence to its full size and returns the samples
    /// that didn't fit.
    fn finish(mut self) -> io::Result<Vec<i16>> {
        let silence = vec![0u8; self.room as usize * 2];
        self.out.write_all(&silence)?;
        self.out.flush()?;
        Ok(self.over)
    }
}
