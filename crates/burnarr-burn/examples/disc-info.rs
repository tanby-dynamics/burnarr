//! Checks drives by hand: what IMAPI2 reads and what burnarr makes of it.
//!
//! cargo run -p burnarr-burn --example disc-info -- status [letter]
//! cargo run -p burnarr-burn --example disc-info -- toc <letter>
//!
//! `status`: with a letter ("H" or "H:"), only that drive; without, every
//! drive. Read-only apart from `free_sectors`, which prepares and releases
//! the disc the way the Burn dialog does when a ready drive is chosen.
//!
//! `toc`: the burned disc's table of contents (each track's start LBA and
//! the lead-out), to compare with the layout burnarr burned. Read-only.

#[cfg(windows)]
fn main() {
    use burnarr_burn::Drive;
    use burnarr_burn::imapi::{ImapiDrives, read_toc};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let letter = |l: &String| format!("{}:", l.trim_end_matches([':', '\\']).to_ascii_uppercase());
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("status"), _) => {}
        (Some("toc"), Some(l)) => {
            let letter = letter(l);
            match read_toc(&letter) {
                Ok(toc) => print!("{letter}\n{toc}"),
                Err(e) => {
                    eprintln!("{letter} ERROR {:#010x} {}", e.code().0 as u32, e.message());
                    std::process::exit(1);
                }
            }
            return;
        }
        _ => {
            eprintln!("usage: disc-info status [letter] | disc-info toc <letter>");
            std::process::exit(2);
        }
    }
    let wanted = args.get(1).map(letter);

    let drives: Vec<_> = ImapiDrives
        .all()
        .into_iter()
        .filter(|d| wanted.as_ref().is_none_or(|w| &d.info().letter == w))
        .collect();
    if drives.is_empty() {
        println!(
            "no drive{}",
            wanted.map(|w| format!(" {w}")).unwrap_or_default()
        );
        return;
    }
    for drive in drives {
        let info = drive.info();
        println!("{} {}  ({})", info.letter, info.name, info.id);
        let r = drive.readings();
        println!("  ExclusiveAccessOwner     {}", shown(&r.exclusive_owner));
        println!(
            "  IsRecorderSupported      {}",
            shown(&r.recorder_supported)
        );
        println!("  CurrentPhysicalMediaType {}", shown(&r.media_type));
        println!("  MediaPhysicallyBlank     {}", shown(&r.physically_blank));
        let status = drive.status();
        println!("  status                   {status:?}");
        println!("  badge                    {}", status.badge().label());
        if let Some(reason) = status.reason(&info.letter) {
            println!("  reason                   {reason}");
        }
        println!("  detail                   {}", status.detail());
        println!("  write speeds (sectors/s) {:?}", drive.write_speeds());
        if status.is_ready() {
            match drive.free_sectors() {
                Ok(free) => println!(
                    "  free sectors             {free} ({:.2} min)",
                    free as f64 / 75.0 / 60.0
                ),
                Err(e) => println!("  free sectors             {e:?}"),
            }
        }
    }
}

#[cfg(windows)]
fn shown<T: std::fmt::Debug>(reading: &Result<T, u32>) -> String {
    match reading {
        Ok(v) => format!("{v:?}"),
        Err(hr) => format!("ERROR {hr:#010x}"),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("disc-info reads drives through IMAPI2, so it runs on Windows only");
}
