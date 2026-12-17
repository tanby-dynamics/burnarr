//! The exe's version resource (`VERSIONINFO`), which Explorer shows under
//! Properties › Details: the app's version from the workspace `Cargo.toml`,
//! its name, and the copyright line from `LICENSE`.
//!
//! Shared by `build.rs` (which compiles it into the exe beside the icon) and
//! the crate's unit tests (which exercise it directly).

/// `VS_FF_PRERELEASE`: set when the version has a pre-release part.
const PRERELEASE: u32 = 0x2;
/// `VOS_NT_WINDOWS32`.
const OS: u32 = 0x4_0004;
/// `VFT_APP`.
const APP: u32 = 0x1;

/// The resource script's `VERSIONINFO` block for `version` (a Cargo version,
/// `MAJOR.MINOR.PATCH` with an optional `-pre` and `+build`), with
/// `copyright` as the legal copyright.
pub fn rc(version: &str, copyright: &str) -> Result<String, String> {
    let (numbers, pre) = parse(version)?;
    let [major, minor, patch] = numbers;
    let flags = if pre { PRERELEASE } else { 0 };
    let strings = [
        ("FileDescription", "Burnarr"),
        ("FileVersion", version),
        ("InternalName", "burnarr"),
        ("LegalCopyright", copyright),
        ("OriginalFilename", "burnarr.exe"),
        ("ProductName", "Burnarr"),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(key, value)| format!("      VALUE \"{key}\", \"{}\"\n", escape(value)))
    .collect::<String>();
    Ok(format!(
        "1 VERSIONINFO\n\
         FILEVERSION {major},{minor},{patch},0\n\
         PRODUCTVERSION {major},{minor},{patch},0\n\
         FILEFLAGSMASK 0x3F\n\
         FILEFLAGS {flags:#x}\n\
         FILEOS {OS:#x}\n\
         FILETYPE {APP:#x}\n\
         FILESUBTYPE 0x0\n\
         BEGIN\n\
         \x20 BLOCK \"StringFileInfo\"\n\
         \x20 BEGIN\n\
         \x20   BLOCK \"040904B0\"\n\
         \x20   BEGIN\n\
         {strings}\
         \x20   END\n\
         \x20 END\n\
         \x20 BLOCK \"VarFileInfo\"\n\
         \x20 BEGIN\n\
         \x20   VALUE \"Translation\", 0x409, 1200\n\
         \x20 END\n\
         END\n"
    ))
}

/// The copyright line from the licence text, such as
/// `Copyright (c) 2026 Tanby Dynamics`.
pub fn copyright(licence: &str) -> Result<&str, String> {
    licence
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("Copyright"))
        .ok_or("LICENSE: no Copyright line".into())
}

/// The three version numbers, and whether there is a pre-release part.
fn parse(version: &str) -> Result<([u16; 3], bool), String> {
    let bad = || format!("version {version:?} is not MAJOR.MINOR.PATCH");
    let without_build = version.split('+').next().unwrap_or_default();
    let (core, pre) = match without_build.split_once('-') {
        Some((core, _)) => (core, true),
        None => (without_build, false),
    };
    let numbers: Vec<u16> = core
        .split('.')
        .map(|n| n.parse().map_err(|_| bad()))
        .collect::<Result<_, _>>()?;
    let [major, minor, patch] = numbers[..] else {
        return Err(bad());
    };
    Ok(([major, minor, patch], pre))
}

/// A resource script string escapes `"` by doubling it.
fn escape(value: &str) -> String {
    value.replace('"', "\"\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_numbers_and_strings() {
        let rc = rc("1.2.3", "Copyright (c) 2026 Someone").unwrap();
        assert!(rc.starts_with("1 VERSIONINFO\n"));
        assert!(rc.contains("FILEVERSION 1,2,3,0\n"));
        assert!(rc.contains("PRODUCTVERSION 1,2,3,0\n"));
        assert!(rc.contains("FILEFLAGS 0x0\n"));
        assert!(rc.contains("VALUE \"FileVersion\", \"1.2.3\"\n"));
        assert!(rc.contains("VALUE \"ProductVersion\", \"1.2.3\"\n"));
        assert!(rc.contains("VALUE \"LegalCopyright\", \"Copyright (c) 2026 Someone\"\n"));
        assert!(rc.contains("VALUE \"Translation\", 0x409, 1200\n"));
    }

    #[test]
    fn a_pre_release_is_flagged_and_keeps_its_full_text() {
        let rc = rc("0.2.0-beta.1+abc", "c").unwrap();
        assert!(rc.contains("FILEVERSION 0,2,0,0\n"));
        assert!(rc.contains("FILEFLAGS 0x2\n"));
        assert!(rc.contains("VALUE \"ProductVersion\", \"0.2.0-beta.1+abc\"\n"));
    }

    #[test]
    fn quotes_are_doubled() {
        let rc = rc("1.0.0", r#"Copyright "Q""#).unwrap();
        assert!(rc.contains(r#""Copyright ""Q""""#));
    }

    #[test]
    fn a_version_that_is_not_three_numbers_fails() {
        for version in ["1.2", "1.2.3.4", "1.x.3", "70000.0.0", ""] {
            assert!(rc(version, "c").is_err(), "{version:?}");
        }
    }

    #[test]
    fn reads_the_copyright_line() {
        assert_eq!(
            copyright("MIT License\n\nCopyright (c) 2026 Someone\n\nPermission").unwrap(),
            "Copyright (c) 2026 Someone"
        );
        assert!(copyright("MIT License").is_err());
    }

    #[test]
    fn the_real_version_and_licence_work() {
        let licence = include_str!("../../../LICENSE");
        assert!(rc(env!("CARGO_PKG_VERSION"), copyright(licence).unwrap()).is_ok());
    }
}
