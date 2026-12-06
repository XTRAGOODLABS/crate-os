# Crate OS DJ Edition v0.2.0-beta.1 status

## Implemented

- The music library is the initial view.
- Crate Builder is restored with ordered M3U8 and CSV output.
- Installed builds do not require Terminal or Joe's directory layout.
- GOOD MIXX was removed after beta.4; it is available on its own and inside Spin Deck.
- Radio station (Live365) publishing tools are not included.
- Apple Silicon and Intel GitHub Actions build jobs are defined.

## Verification completed in this checkout

- Rust unit tests cover playlist rules and library reading.
- TypeScript and Vite production build pass.

## Manual or external verification still required

- Run the Intel artifact on Intel hardware.
- Sign and notarize final release artifacts with the owner's Apple Developer identity.
