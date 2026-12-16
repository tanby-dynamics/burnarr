//! Generates the About dialog's licence notices from the dependency tree, so
//! a new dependency shows up there without anyone editing a list. It asks
//! cargo itself (`cargo metadata`), so no extra tool needs installing. See
//! `build/notices.rs`.

#[path = "build/notices.rs"]
mod notices;

use std::{env, fs, path::PathBuf, process::Command};

use notices::Notice;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../..");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let licence = root.join("LICENSE");
    let fonts = root.join("crates/burnarr-ui/assets/fonts");
    for path in [&root.join("Cargo.lock"), &licence, &fonts] {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    println!("cargo::rerun-if-changed=build/notices.rs");

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let target = env::var("TARGET").unwrap();
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--offline"])
        .args(["--filter-platform", &target, "--manifest-path"])
        .arg(manifest.join("Cargo.toml"))
        .output()
        .unwrap_or_else(|e| fail(&format!("running cargo metadata: {e}")));
    if !output.status.success() {
        fail(&format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let metadata = String::from_utf8_lossy(&output.stdout);
    let shipped = notices::shipped(&metadata, "burnarr").unwrap_or_else(|e| fail(&e));
    let dependencies = notices::notices(
        shipped
            .into_iter()
            .map(|p| {
                let texts = notices::licence_texts(&p);
                (p, texts)
            })
            .collect(),
    );

    let mut all = vec![Notice {
        heading: "Burnarr".into(),
        licence: env::var("CARGO_PKG_LICENSE").unwrap_or_default(),
        source: vec![],
        text: read(&licence),
    }];
    let mut ofl: Vec<(String, PathBuf)> = fs::read_dir(&fonts)
        .unwrap_or_else(|e| fail(&format!("reading {}: {e}", fonts.display())))
        .flatten()
        .filter_map(|entry| {
            let family = notices::font_family(&entry.file_name().to_string_lossy())?;
            Some((family, entry.path()))
        })
        .collect();
    ofl.sort();
    for (family, path) in ofl {
        all.push(Notice {
            heading: format!("{family} font"),
            licence: "OFL-1.1".into(),
            source: vec![],
            text: read(&path),
        });
    }
    all.extend(dependencies);
    fs::write(out.join("notices.rs"), notices::notices_rs(&all)).unwrap();
}

fn read(path: &std::path::Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|e| fail(&format!("reading {}: {e}", path.display())))
        .replace("\r\n", "\n")
        .trim()
        .to_owned()
}

fn fail(message: &str) -> ! {
    eprintln!("licence notices failed: {message}");
    std::process::exit(1);
}
