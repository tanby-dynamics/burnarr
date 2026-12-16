//! Builds the licence notices the About dialog shows, from the dependency
//! tree `cargo metadata` reports and the licence files each crate ships.
//!
//! Shared by `build.rs` (which writes the notices into `OUT_DIR`) and the
//! crate's unit tests (which exercise it directly). Nothing here needs a
//! globally installed tool: cargo itself lists the crates.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

type Result<T> = std::result::Result<T, String>;

/// A crate that is compiled into the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
    /// The SPDX expression from its manifest, if it has one.
    pub license: Option<String>,
    pub repository: Option<String>,
    pub authors: Vec<String>,
    /// The folder holding its `Cargo.toml`.
    pub dir: PathBuf,
    /// The manifest's `license-file`, relative to `dir`.
    pub license_file: Option<String>,
}

/// One block in the About dialog's well: the crates it covers, their
/// licence, where to get their source when the licence asks for that, and
/// the licence text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub heading: String,
    pub licence: String,
    pub source: Vec<String>,
    pub text: String,
}

/// The crates `root` (a workspace member) is built from: its normal
/// dependencies, transitively, for the target `metadata` was filtered to.
/// Dev and build dependencies don't ship, and workspace members are
/// burnarr's own code, so neither is listed. Sorted by name, then version.
pub fn shipped(metadata: &str, root: &str) -> Result<Vec<Package>> {
    let metadata: Value =
        serde_json::from_str(metadata).map_err(|e| format!("cargo metadata: {e}"))?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?;
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .ok_or("cargo metadata: no workspace_members")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let by_id: BTreeMap<&str, &Value> = packages
        .iter()
        .filter_map(|p| Some((p["id"].as_str()?, p)))
        .collect();
    let nodes: BTreeMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or("cargo metadata: no resolve graph")?
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let root_id = members
        .iter()
        .copied()
        .find(|id| by_id.get(id).and_then(|p| p["name"].as_str()) == Some(root))
        .ok_or_else(|| format!("cargo metadata: no workspace member `{root}`"))?;

    let mut seen = BTreeSet::new();
    let mut stack = vec![root_id];
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = nodes
            .get(id)
            .ok_or_else(|| format!("cargo metadata: `{id}` isn't in the resolve graph"))?;
        for dep in node["deps"].as_array().into_iter().flatten() {
            let normal = dep["dep_kinds"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|kind| kind["kind"].is_null());
            if normal && let Some(pkg) = dep["pkg"].as_str() {
                stack.push(pkg);
            }
        }
    }

    let mut shipped = Vec::new();
    for id in seen.into_iter().filter(|id| !members.contains(id)) {
        let p = by_id
            .get(id)
            .ok_or_else(|| format!("cargo metadata: no package `{id}`"))?;
        let text = |key: &str| p[key].as_str().map(str::to_owned);
        let manifest = text("manifest_path").ok_or("cargo metadata: no manifest_path")?;
        shipped.push(Package {
            name: text("name").ok_or("cargo metadata: a package has no name")?,
            version: text("version").unwrap_or_default(),
            license: text("license"),
            repository: text("repository"),
            authors: p["authors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect(),
            dir: Path::new(&manifest)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
            license_file: text("license_file"),
        });
    }
    shipped.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(shipped)
}

/// Whether a file in a crate's folder is one of its licence or notice
/// files: `LICENSE`, `LICENSE-MIT`, `COPYING`, `NOTICE` and the like.
pub fn is_licence_file(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "LICENSE",
        "LICENCE",
        "COPYING",
        "COPYRIGHT",
        "NOTICE",
        "UNLICENSE",
    ]
    .iter()
    .any(|prefix| upper.starts_with(prefix))
}

/// The font family a bundled font's licence file is for:
/// `ChakraPetch-OFL.txt` is "Chakra Petch". `None` for any other file.
pub fn font_family(file_name: &str) -> Option<String> {
    let family = file_name.strip_suffix("-OFL.txt")?;
    let mut spaced = String::new();
    let mut previous_lower = false;
    for c in family.chars() {
        if previous_lower && c.is_ascii_uppercase() {
            spaced.push(' ');
        }
        previous_lower = c.is_ascii_lowercase();
        spaced.push(c);
    }
    Some(spaced)
}

/// Reads the licence files `package` ships, in name order.
pub fn licence_texts(package: &Package) -> Vec<String> {
    let mut names: BTreeSet<String> = std::fs::read_dir(&package.dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_licence_file(name))
        .collect();
    names.extend(package.license_file.clone());
    names
        .iter()
        .filter_map(|name| std::fs::read(package.dir.join(name)).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect()
}

/// Whether a licence expression includes the MPL, whose terms ask that
/// people be told where the source code is.
fn needs_source(licence: &str) -> bool {
    licence.contains("MPL")
}

/// The MIT licence for a crate that names MIT as an option but ships no
/// licence file.
fn mit(package: &Package) -> String {
    let holders = if package.authors.is_empty() {
        format!("the {} authors", package.name)
    } else {
        package.authors.join(", ")
    };
    format!(
        "Copyright (c) {holders}

Permission is hereby granted, free of charge, to any person obtaining a copy \
of this software and associated documentation files (the \"Software\"), to deal \
in the Software without restriction, including without limitation the rights \
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell \
copies of the Software, and to permit persons to whom the Software is \
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all \
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR \
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, \
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE \
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER \
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, \
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE \
SOFTWARE."
    )
}

/// The dependencies' notices. Crates that ship the same licence text share
/// one notice. A crate without a licence file gets the MIT text when MIT is
/// one of its options, or a line saying it shipped no text. Notices whose
/// licence asks where the source is (the MPL: Symphonia) come first and
/// say where; the rest follow in crate-name order.
pub fn notices(packages: Vec<(Package, Vec<String>)>) -> Vec<Notice> {
    // Grouped by text, keeping the order the crates first appear in.
    let mut groups: Vec<(String, Vec<Package>)> = Vec::new();
    for (package, texts) in packages {
        let licence = package.license.clone().unwrap_or_default();
        let texts = if !texts.is_empty() {
            texts
        } else if licence.contains("MIT") {
            vec![mit(&package)]
        } else if licence.is_empty() {
            vec!["This crate states no licence.".to_owned()]
        } else {
            vec![format!(
                "Licensed under {licence}. The crate ships no licence text."
            )]
        };
        for text in texts {
            match groups.iter_mut().find(|(t, _)| *t == text) {
                Some((_, members)) => members.push(package.clone()),
                None => groups.push((text, vec![package.clone()])),
            }
        }
    }
    let mut notices: Vec<Notice> = groups
        .into_iter()
        .map(|(text, members)| {
            let heading = members
                .iter()
                .map(|p| format!("{} {}", p.name, p.version))
                .collect::<Vec<_>>()
                .join(", ");
            let licences: BTreeSet<&str> = members
                .iter()
                .filter_map(|p| p.license.as_deref())
                .collect();
            let licence = licences.into_iter().collect::<Vec<_>>().join(" · ");
            let source = members
                .iter()
                .filter(|p| p.license.as_deref().is_some_and(needs_source))
                .map(|p| {
                    let crates_io = format!("https://crates.io/crates/{}/{}", p.name, p.version);
                    match &p.repository {
                        Some(repo) => format!(
                            "Source code for {} {}: {repo}, and {crates_io}",
                            p.name, p.version
                        ),
                        None => format!("Source code for {} {}: {crates_io}", p.name, p.version),
                    }
                })
                .collect();
            Notice {
                heading,
                licence,
                source,
                text,
            }
        })
        .collect();
    notices.sort_by_key(|n| n.source.is_empty());
    notices
}

/// The generated `NOTICES` constant: `[Notice]` literals for the app's
/// `about::Notice`.
pub fn notices_rs(notices: &[Notice]) -> String {
    let mut out = String::from("pub static NOTICES: &[Notice] = &[\n");
    for n in notices {
        writeln!(
            out,
            "    Notice {{ heading: {:?}, licence: {:?}, source: &{:?}, text: {:?} }},",
            n.heading, n.licence, n.source, n.text
        )
        .unwrap();
    }
    out.push_str("];\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A workspace of `app` and `app-ui`, where `app` uses `a` (which uses
    /// `c`) and `app-ui`, builds with `b` and tests with `d`.
    const METADATA: &str = r#"{
        "packages": [
            {"id": "app", "name": "app", "version": "0.1.0", "license": "MIT", "authors": [], "manifest_path": "/w/app/Cargo.toml"},
            {"id": "app-ui", "name": "app-ui", "version": "0.1.0", "license": "MIT", "authors": [], "manifest_path": "/w/app-ui/Cargo.toml"},
            {"id": "a", "name": "a", "version": "1.0.0", "license": "MPL-2.0", "repository": "https://example.com/a", "authors": ["Ann"], "manifest_path": "/r/a-1.0.0/Cargo.toml"},
            {"id": "b", "name": "b", "version": "1.0.0", "license": "MIT", "authors": [], "manifest_path": "/r/b-1.0.0/Cargo.toml"},
            {"id": "c", "name": "c", "version": "2.0.0", "license": null, "license_file": "LICENSE.txt", "authors": [], "manifest_path": "/r/c-2.0.0/Cargo.toml"},
            {"id": "d", "name": "d", "version": "1.0.0", "license": "MIT", "authors": [], "manifest_path": "/r/d-1.0.0/Cargo.toml"}
        ],
        "workspace_members": ["app", "app-ui"],
        "resolve": {"root": null, "nodes": [
            {"id": "app", "deps": [
                {"pkg": "a", "dep_kinds": [{"kind": null, "target": null}]},
                {"pkg": "app-ui", "dep_kinds": [{"kind": null, "target": null}]},
                {"pkg": "b", "dep_kinds": [{"kind": "build", "target": null}]},
                {"pkg": "d", "dep_kinds": [{"kind": "dev", "target": null}]}
            ]},
            {"id": "app-ui", "deps": []},
            {"id": "a", "deps": [{"pkg": "c", "dep_kinds": [{"kind": "dev", "target": null}, {"kind": null, "target": null}]}]},
            {"id": "b", "deps": []},
            {"id": "c", "deps": []},
            {"id": "d", "deps": []}
        ]}
    }"#;

    fn package(name: &str, license: Option<&str>) -> Package {
        Package {
            name: name.into(),
            version: "1.0.0".into(),
            license: license.map(Into::into),
            repository: None,
            authors: vec![],
            dir: PathBuf::new(),
            license_file: None,
        }
    }

    #[test]
    fn only_normal_dependencies_outside_the_workspace_ship() {
        let shipped = shipped(METADATA, "app").unwrap();
        let names: Vec<_> = shipped.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        let a = &shipped[0];
        assert_eq!(a.version, "1.0.0");
        assert_eq!(a.license.as_deref(), Some("MPL-2.0"));
        assert_eq!(a.repository.as_deref(), Some("https://example.com/a"));
        assert_eq!(a.authors, ["Ann"]);
        assert_eq!(a.dir, Path::new("/r/a-1.0.0"));
        assert_eq!(shipped[1].license_file.as_deref(), Some("LICENSE.txt"));
    }

    #[test]
    fn an_unknown_root_fails() {
        assert!(shipped(METADATA, "nope").unwrap_err().contains("nope"));
    }

    #[test]
    fn a_fonts_ofl_file_names_its_family() {
        assert_eq!(
            font_family("ChakraPetch-OFL.txt").as_deref(),
            Some("Chakra Petch")
        );
        assert_eq!(font_family("VT323-OFL.txt").as_deref(), Some("VT323"));
        assert_eq!(font_family("Audiowide-Regular.ttf"), None);
    }

    #[test]
    fn licence_files_are_recognised_by_name() {
        for name in [
            "LICENSE",
            "LICENSE-MIT",
            "license-apache.md",
            "LICENCE.txt",
            "COPYING",
            "NOTICE",
            "UNLICENSE",
        ] {
            assert!(is_licence_file(name), "{name}");
        }
        for name in ["README.md", "Cargo.toml", "src"] {
            assert!(!is_licence_file(name), "{name}");
        }
    }

    #[test]
    fn crates_with_the_same_text_share_a_notice() {
        let notices = notices(vec![
            (package("x", Some("MIT")), vec!["mit x".into()]),
            (package("y", Some("Apache-2.0")), vec!["apache".into()]),
            (
                package("z", Some("MIT OR Apache-2.0")),
                vec!["apache".into(), "mit x".into()],
            ),
        ]);
        let shown: Vec<_> = notices
            .iter()
            .map(|n| (n.heading.as_str(), n.licence.as_str(), n.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("x 1.0.0, z 1.0.0", "MIT · MIT OR Apache-2.0", "mit x"),
                (
                    "y 1.0.0, z 1.0.0",
                    "Apache-2.0 · MIT OR Apache-2.0",
                    "apache"
                ),
            ]
        );
    }

    #[test]
    fn mpl_notices_come_first_and_say_where_the_source_is() {
        let mut symphonia = package("symphonia", Some("MPL-2.0"));
        symphonia.repository = Some("https://github.com/pdeljanov/Symphonia".into());
        let notices = notices(vec![
            (package("anyhow", Some("MIT")), vec!["mit".into()]),
            (symphonia, vec!["mpl".into()]),
        ]);
        assert_eq!(notices[0].heading, "symphonia 1.0.0");
        assert_eq!(
            notices[0].source,
            [
                "Source code for symphonia 1.0.0: https://github.com/pdeljanov/Symphonia, \
                 and https://crates.io/crates/symphonia/1.0.0"
            ]
        );
        assert!(notices[1].source.is_empty());
    }

    #[test]
    fn a_crate_without_a_licence_file_gets_the_mit_text_or_a_line() {
        let mut taffy = package("taffy", Some("MIT"));
        taffy.authors = vec!["Alice <a@example.com>".into()];
        let notices = notices(vec![
            (taffy, vec![]),
            (package("odd", Some("BSD-3-Clause")), vec![]),
        ]);
        assert!(
            notices[0]
                .text
                .starts_with("Copyright (c) Alice <a@example.com>\n\nPermission is hereby granted")
        );
        assert_eq!(
            notices[1].text,
            "Licensed under BSD-3-Clause. The crate ships no licence text."
        );
    }

    #[test]
    fn the_generated_constant_is_rust_literals() {
        let rs = notices_rs(&[Notice {
            heading: "a 1.0".into(),
            licence: "MIT".into(),
            source: vec!["here".into()],
            text: "say \"hi\"\n".into(),
        }]);
        assert_eq!(
            rs,
            "pub static NOTICES: &[Notice] = &[\n    Notice { heading: \"a 1.0\", licence: \"MIT\", \
             source: &[\"here\"], text: \"say \\\"hi\\\"\\n\" },\n];\n"
        );
    }
}
