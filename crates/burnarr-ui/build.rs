//! Generates the design tokens and icon set from `docs/design/`, so the app
//! cannot drift from the design system. See `build/codegen.rs`.

#[path = "build/codegen.rs"]
mod codegen;

use std::{env, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let design = manifest.join("../../docs/design");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    let tokens_json = design.join("tokens.json");
    let reference = design.join("reference.html");
    println!("cargo::rerun-if-changed={}", tokens_json.display());
    println!("cargo::rerun-if-changed={}", reference.display());
    println!("cargo::rerun-if-changed=build/codegen.rs");

    let tokens = fs::read_to_string(&tokens_json)
        .unwrap_or_else(|e| fail(&format!("reading {}: {e}", tokens_json.display())));
    let tokens = codegen::tokens_rs(&tokens).unwrap_or_else(|e| fail(&e));
    fs::write(out.join("tokens.rs"), tokens).unwrap();

    let html = fs::read_to_string(&reference)
        .unwrap_or_else(|e| fail(&format!("reading {}: {e}", reference.display())));
    let icons = codegen::icons(&html).unwrap_or_else(|e| fail(&e));
    fs::write(out.join("icons.rs"), codegen::icons_rs(&icons)).unwrap();
}

fn fail(message: &str) -> ! {
    eprintln!("design system codegen failed: {message}");
    std::process::exit(1);
}
