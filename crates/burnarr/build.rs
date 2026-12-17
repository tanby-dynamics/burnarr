//! Generates the About dialog's licence notices from the dependency tree, so
//! a new dependency shows up there without anyone editing a list. It asks
//! cargo itself (`cargo metadata`), so no extra tool needs installing. See
//! `build/notices.rs`.
//!
//! On Windows it also draws the application icon from the title bar's logo
//! and links it into the exe. See `build/app_icon.rs`.

#[path = "build/app_icon.rs"]
mod app_icon;
#[path = "build/notices.rs"]
mod notices;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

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

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_icon(&root, &out);
    }
}

/// Writes the application icon (see `build/app_icon.rs`) and links it into
/// the exe as icon resource 1, the one GPUI's Windows backend gives every
/// window and so the taskbar.
fn embed_icon(root: &Path, out: &Path) {
    let reference = root.join("docs/design/reference.html");
    let tokens = root.join("docs/design/tokens.json");
    for path in [&reference, &tokens] {
        println!("cargo::rerun-if-changed={}", path.display());
    }
    println!("cargo::rerun-if-changed=build/app_icon.rs");

    let logo = app_icon::logo(&read(&reference)).unwrap_or_else(|e| fail_icon(&e));
    let tokens = read(&tokens);
    let colour = |path: &[&str]| app_icon::colour(&tokens, path).unwrap_or_else(|e| fail_icon(&e));
    let (tile, ink) = (colour(&["denim", "900"]), colour(&["neon", "cyan"]));
    let images: Vec<(u32, Vec<u8>)> = app_icon::SIZES
        .iter()
        .map(|&size| (size, app_icon::render(&logo, size, tile, ink)))
        .collect();
    let ico = out.join("burnarr.ico");
    fs::write(&ico, app_icon::ico(&images)).unwrap();

    let rc = out.join("app_icon.rc");
    let ico = ico.display().to_string().replace('\\', "/");
    fs::write(&rc, format!("1 ICON \"{ico}\"\n")).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .unwrap_or_else(|e| fail_icon(&e.to_string()));
}

fn fail_icon(message: &str) -> ! {
    eprintln!("application icon failed: {message}");
    std::process::exit(1);
}

fn read(path: &Path) -> String {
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
