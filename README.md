<div align="center">

<img src="public/crate-os-logo.png" width="360" alt="Crate OS">

# Crate OS™ DJ Edition

### Your music library and your crates in one Mac app.

From **XTRA GOOD LABS** · [**Buy me a coffee ☕**](https://buymeacoffee.com/xtragoodlabs) · [**Website**](https://xtragoodlabs.github.io/crate-os/) · [**Download for Mac**](https://github.com/XTRAGOODLABS/crate-os/releases/download/v0.2.0-beta.5/Crate-OS-DJ-Edition-0.2.0-beta.5-macOS-arm64.zip) · [**Changelog**](CHANGELOG.md) · [**Troubleshooting**](TROUBLESHOOTING.md) · [**More from XTRA GOOD LABS**](https://github.com/XTRAGOODLABS)

</div>

Crate OS is a local-first macOS music-library and DJ workflow application built with Tauri 2, React, TypeScript, Rust, and SQLite.

GOOD MIXX is no longer part of Crate OS. It is available on its own and inside Spin Deck.

Version: `0.2.0-beta.5`

## Features

- Local music-library scanning, metadata review, SQLite persistence, and recoverable tag writes.
- A Crate Builder for searching the scanned library, arranging tracks in play order, and saving named M3U8 or CSV playlists.
- CSV, DJ-prep CSV, M3U8, and JSON exports.
- A Duplicates view that compares copies by quality and moves extra copies to the Trash.
- No Terminal window or account is required.

## Development

Requirements: Node.js 22+ and Rust stable.

```sh
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri:dev
```

Build a macOS application for the current architecture:

```sh
npm run tauri:build:app
```

Build Apple Silicon on an arm64 Mac and Intel on an Intel runner. The repository workflow uses `macos-15` and `macos-15-intel` jobs.

## Data

Crate OS stores its database under the macOS application-support directory for `labs.xtragood.crate-os`. It never bundles or publishes a user's library or audio, and it does not open any network port.

## Radio publishing

Radio station (Live365) publishing tools are not part of this repository. Crate OS writes a Live365-ready CSV export and keeps each track's readiness label, but never signs in to or publishes to Live365.

## Release status

See [RELEASE-NOTES-v0.2.0-beta.1.md](RELEASE-NOTES-v0.2.0-beta.1.md), [CHANGELOG.md](CHANGELOG.md), and [TROUBLESHOOTING.md](TROUBLESHOOTING.md). Local compilation is distinct from Apple code signing and notarization.

## Support

If Crate OS helps your sets, you can [buy XTRA GOOD LABS a coffee](https://buymeacoffee.com/xtragoodlabs).

## Credits

See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). Built by XTRA GOOD LABS with Codex and Claude.

Project code is not yet under an open-source license; all rights reserved until one is chosen.

---

GOOD MIXX™, Spin Deck™, Crate OS™ and Beatdeck™ are trademarks of XTRA GOOD LABS.
