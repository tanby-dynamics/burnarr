# Releasing

## The version

Burnarr has one version, `version` under `[workspace.package]` in the root `Cargo.toml`. Every crate inherits it with `version.workspace = true`, so a new crate should do the same.

It follows [Semantic Versioning](https://semver.org): `MAJOR.MINOR.PATCH`, with an optional pre-release part such as `0.2.0-beta.1`. While the major version is 0, a minor bump marks a release with new features and a patch bump one with only fixes.

Nothing else holds the number. The build reads it from Cargo:

- The About dialog shows it (`env!("CARGO_PKG_VERSION")` in `crates/burnarr/src/about.rs`).
- On Windows, `crates/burnarr/build.rs` writes it into the exe's version resource (`build/version_info.rs`), which Explorer shows under Properties › Details. A pre-release version also sets the resource's pre-release flag.

The `.burn` file format has its own version, `VERSION` in `crates/burnarr-project/src/file.rs`. It changes only when the file format changes, not with each release.

## Cutting a release

1. On a branch, bump `version` in the root `Cargo.toml`, then run `cargo build` so `Cargo.lock` picks up the new version. Commit both.
2. Do a full run of the [hardware burn checklist](testing/hardware-burn-checklist.md) on a release build of that branch, and link the Hardware run issue in the PR.
3. Merge the PR into `main`.
4. Tag the merge commit with an annotated tag named `v` and the version, and push it:

   ```powershell
   git checkout main
   git pull
   git tag -a v0.2.0 -m "Burnarr 0.2.0"
   git push origin v0.2.0
   ```

The tag must match the version in `Cargo.toml` exactly: `v0.2.0` for `0.2.0`, `v0.2.0-beta.1` for `0.2.0-beta.1`.

5. Wait for the Release workflow, then review and publish the draft it makes (below).

## The release workflow

`.github/workflows/release.yml` runs when a `v*` tag is pushed. It:

1. Fails straight away if the tag isn't `v` followed by `[workspace.package] version`, before building anything. A mistyped tag only needs deleting (`git push origin :refs/tags/v0.2.1`) and pushing again.
2. Builds `cargo build --release -p burnarr`.
3. Compiles the installer, `installer/burnarr.iss`, with the Inno Setup 6 already on GitHub's Windows runners, passing the version in as `/DAppVersion=`. The result is `Burnarr-<version>-setup.exe`.
4. Creates a **draft** GitHub Release for the tag, named "Burnarr X.Y.Z", with notes generated from the merged PRs and the installer attached.

To build the installer locally, install Inno Setup 6 (`winget install JRSoftware.InnoSetup`), then:

```powershell
cargo build --release -p burnarr
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /DAppVersion=0.2.0 installer\burnarr.iss
```

It lands in `target\installer\`. (A machine-wide Inno Setup is under `${env:ProgramFiles(x86)}` instead.)

### What the installer does

It installs per-user to `%LOCALAPPDATA%\Programs\Burnarr` with no admin prompt, and offers Inno's "Install for all users". It adds a Start menu shortcut, an optional desktop shortcut, the `.burn` association and an Add/Remove Programs entry. Uninstalling removes all of that and leaves `%APPDATA%\Burnarr` alone.

Its "Check for updates when Burnarr starts" box appears only while `settings.json` holds no `check_for_updates` key, so an upgrade doesn't ask again. Setup runs Burnarr itself to read and write that key (`burnarr.exe --setup-asks-check-for-updates` and `--setup-check-for-updates on|off`, in `crates/burnarr/src/installer_commands.rs`), so the installer and the app share one reading of the file.

The script's `AppId` must never change: a new one makes the next installer install a second Burnarr beside the old one instead of upgrading it.

### Reviewing and publishing the draft

Drafts are visible only to the repo's maintainers, and nobody's Update check sees them. Before publishing:

1. Download the installer from the draft and install it over the previous release: it should upgrade without asking about Updates again, and the About dialog should show the new version.
2. Edit the generated notes into something a user would read.
3. Publish. Only then does the tag's Release become `releases/latest`, which installed copies check for when they start.

### Pre-releases

A version with a pre-release part (`0.3.0-beta.1`, tagged `v0.3.0-beta.1`) is drafted as a GitHub pre-release. Published, it is downloadable from the Releases page, but `releases/latest` skips it, so no installed copy is told about it (ADR 0003).

### Signing

Nothing is signed yet, so Windows SmartScreen warns that the installer is from an "unknown publisher" and users have to choose "More info", then "Run anyway". A code signing certificate costs money and needs a secret kept in CI, which isn't worth it yet.

When it is, the workflow has commented-out steps marking where signing goes: sign `burnarr.exe` after the build and before the installer is compiled, so the installed exe is signed too, then sign the installer itself. Inno's own `SignTool` directive (commented out in `burnarr.iss`) can do both the installer and its uninstaller instead.
