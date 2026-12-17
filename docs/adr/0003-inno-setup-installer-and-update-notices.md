# Ship an Inno Setup installer, and tell users about Updates from GitHub Releases

Burnarr is distributed as a per-user Inno Setup installer (`Burnarr-<version>-setup.exe`), built and attached to a draft GitHub Release when a `vX.Y.Z` tag is pushed. On start, Burnarr asks `api.github.com/repos/tanby-dynamics/burnarr/releases/latest` whether a newer stable Release exists, and if so only tells the user, with a link to the Release page. It never downloads or runs an installer itself. The check is on unless `settings.json` explicitly turns it off; the installer's checkbox writes that flag on a fresh install, and File › Settings… changes it later.

## Considered Options

- **WiX/MSI (`cargo-wix`).** The format enterprises deploy, but an install-time "Check for updates" checkbox needs custom dialog authoring, where Inno needs one `[Tasks]` line. Inno is also preinstalled on GitHub's Windows runners.
- **cargo-dist or cargo-packager with their own updater.** These bring a self-installing updater, which we don't want yet (see below), and they own the installer format too.
- **Self-installing Updates.** Downloading and running the installer means handling unsaved Projects, a Burn in progress, and verifying an unsigned download. Telling the user is enough for now, and can grow into this later.
- **A static `latest.json` on our own hosting.** It avoids GitHub's API and its 60-requests-per-hour anonymous limit, but it is one more thing to publish. The repo is public, so the Releases API answers anonymous requests.

## Consequences

- **The update URL is forever.** Every installed copy polls that endpoint, so renaming or moving the repo, or abandoning GitHub Releases, breaks Update notices for everyone already installed. A redirect from GitHub's repo rename covers a rename, but not a move away from GitHub.
- **The Inno `AppId` is fixed forever.** Changing it makes the next installer install alongside the old one instead of upgrading it.
- **Only stable Releases are offered.** `releases/latest` skips drafts and pre-releases, so a `-beta` tag is published as a GitHub pre-release and no one is told about it.
- **Unsigned for now.** The exe and installer trigger SmartScreen's "unknown publisher" warning until code signing is added to the release workflow.
