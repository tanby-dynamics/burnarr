<p align="center"><img src="docs/design/logo/burnarr-logo.svg" alt="Burnarr logo" width="128"></p>

# Burnarr

Burnarr is a desktop app for burning audio CDs. Add your audio files, put them in order, and burn them to a blank disc that plays in a regular CD player.

![Burnarr's main window: a ten-track project called Midnight Mixtape, with a meter showing 48:15 of 80:00 used and the Burn button](docs/screenshot.png)

- Takes WAV, FLAC, MP3, OGG and AIFF files, and converts them to CD audio for you.
- Shows how much of an 80-minute CD-R your tracks fill as you add them.
- Burns gapless, or with two seconds of silence between tracks.
- Writes album and track titles and artists to the disc as CD-Text, for players that show it.
- Saves your track list as a `.burn` project, so you can come back to it or burn it again.

## Platforms

Burnarr runs only on Windows (64-bit) at the moment. We're planning Linux and macOS releases.

## Install

You need a CD drive that can burn, and a blank CD-R.

1. Download `Burnarr-<version>-setup.exe` from the [latest release](https://github.com/tanby-dynamics/burnarr/releases/latest).
2. Run it. The installer isn't signed yet, so Windows SmartScreen may warn about an unknown publisher: choose **More info**, then **Run anyway**.
3. Follow the installer. It installs just for you, with no admin rights needed, unless you choose to install for all users.

Burnarr can check for updates when it starts, and tells you when there's a new version. To update, download the new installer and run it over the old version.

## Contributing

- [Onboarding](ONBOARDING.md): set up your machine, build and run Burnarr from source, and find your way around the code.
- [Releasing](docs/releasing.md): how versions work and how to cut a release.

Found a bug or have an idea? [Open an issue](https://github.com/tanby-dynamics/burnarr/issues).

## License

[MIT](LICENSE)
