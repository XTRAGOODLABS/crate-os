# Changelog

Crate OS began inside the Murphys Community Radio project in June 2026 and was split out for the DJ Edition. The Git history keeps the Crate OS steps from that project, leaving out the radio station's own publishing tools; personal folder paths in older steps were replaced with `<you>` / `<drive>`.

## 0.2.0-beta.5

- **GOOD MIXX has been removed from Crate OS.** It now lives on its own and inside Spin Deck. That takes away the GOOD MIXX tab, djay and Traktor now-playing, next-track suggestions, set review, MY MIXES, the Traktor link installer and the iPad / Meta Portal link. Your saved GOOD MIXX data in Crate OS's Application Support folder is left where it is.
- The app is smaller and no longer starts a background helper or opens a network port.

## 0.2.0-beta.4

- Fix: scanning a big music drive works again. Libraries made by earlier versions could hold empty or number-only BPM, comment or key values, and one of those stopped the whole scan.
- The scan progress bar now moves, with a running count, and the page no longer jumps around while it scans.
- If a scan can't finish, it now says why under the scan bar (for example, macOS not letting Crate OS read a drive, with the steps to fix it) instead of doing nothing.
- One damaged or unreadable file no longer stops a scan; it's skipped. Hidden macOS files on external drives (like `._song.mp3`) are skipped too.
- **Duplicates:** tick the extra copies you want gone, or select all of them at once, and move them to the Trash with one confirm. The best copy of each song can't be selected.
- **Unknown length** on the Library page is now clickable: it lists those tracks with where they are, their format and a likely reason, with Show in Finder and Move to Trash.
- Moving files to the Trash is now silent and faster. To undo, drag a file back out of the Trash (Finder's Put Back doesn't apply).

## 0.2.0-beta.3

- New look: the whole app uses the **Midnight** colours from Spin Deck, with a bigger Crate OS logo.
- Folders from a scan now look like folders. Click one to open it, and use the back arrow or the folder path to go back out. Search looks inside the open folder and every folder under it.
- Edit a track's **comment, BPM and key** in the track list (comments in bulk too). Write tags saves them into the files, and the CSV and DJ prep exports include them.
- New **Duplicates** tab: lists songs you have more than one copy of, shows each copy's quality (lossless, bitrate, sample rate, size), marks the best one, and can move a copy you pick to the Trash after asking. Nothing is ever deleted outright. Rescan your library once to see quality.
- Exporting a folder now includes the folders inside it.
- Fix: the tag backup now keeps the tags that were in your files before a write, so restoring it really undoes the write.

## 0.2.0-beta.2

- Adds a **Report a problem** button next to Buy me a coffee. It opens the Crate OS bug form on GitHub with the version, your Mac and recent errors already filled in; nothing is sent unless you press Submit on GitHub.
- Keeps a small error log in the app's data folder (`logs/crate-os-errors.log`) with your user name hidden in folder paths. Window errors, failed actions and crashes are noted there.

## 0.2.0-beta.1

- Opens on the local music library and preserves CSV, DJ-prep CSV, M3U8, and JSON exports.
- Restores a dedicated Crate Builder with ordered M3U8 and CSV playlist export.
- Integrates the user-updated GOOD MIXX interface, branding, assets, and Traktor support without replacing its LIVE, GOOD MIX, WHAT'S NEXT, REVIEW A SET, or MY MIXES workflows.
- Bundles DJ Mixes as a supervised sidecar, so installed builds do not require Python or `~/Portal-Stems-FX`.
- Stores DJ Mixes data under the macOS application-support directory and imports legacy mixes, library metadata, and remembered djay keys without overwriting existing app data.
- Defaults DJ Mixes to localhost. Optional iPad/Meta Portal access uses an explicit LAN mode with a generated access token.
- Stops the managed DJ Mixes process when Crate OS exits and reports startup failures from an application log.
- Radio station (Live365) publishing tools are not part of Crate OS DJ Edition. The Live365-ready CSV export and readiness labels stay.
- Adds a Buy Me a Coffee link.
- Adds Apple Silicon and Intel GitHub Actions build jobs.
- One Traktor link now feeds both the standalone GOOD MIXX app and Crate OS; the helper patches Traktor's own D2 file instead of shipping Native Instruments' copy.
- The GOOD MIXX helper refuses requests from other websites (DNS-rebinding and cross-site POST protection) and shuts itself down if Crate OS crashes.
- Switching between Mac-only and iPad/Portal modes stops the old helper cleanly and confirms the new one answers.
- Legacy import also brings over Traktor play history. QUIT and the start screen are hidden inside Crate OS.
- Crate Builder move up/down stays correct when a track went missing after a rescan.

## 0.1.0 — June 20, 2026

- First Crate OS desktop app: library scanning with audio runtime, metadata editing, DJ exports (CSV, DJ-prep CSV, M3U8, JSON), audio tag sync and restore, Crate OS branding.
