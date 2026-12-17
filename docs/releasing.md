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
