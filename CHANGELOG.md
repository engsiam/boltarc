# Changelog

All notable changes to BoltArc are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/).

## [0.6.1] — 2026-12-25

### Added
- **Pause / Resume** for compress and extract jobs — in the instant
  progress window and the main UI. Pausing truly stops CPU/IO,
  cancel works while paused, and speed/ETA/elapsed exclude paused
  time (rolling speed, no post-resume crater).
- **Redesigned progress window** (560×368): big %, animated bar,
  current file + output path, size/speed/elapsed/ETA stat cards,
  Pause/Resume, Minimize (job continues), cancel confirmation for
  big jobs, queued-job count. Draggable anywhere, remembers its
  position. Slow jobs end in a Done state (final size, % smaller,
  Open folder, auto-close countdown with Keep open); errors offer
  Retry. Dark/light + Bengali throughout.
- **7z creation** (LZMA2) in app + CLI (`--format 7z`, `.7z`
  extension inferred). RAR creation remains refused (proprietary).
- **True Max level**: TAR.ZST now zstd level 19 with long-distance
  matching + 128 MiB window; 7Z Max is LZMA2 preset 9 with a 64 MiB
  dictionary; ZIP Max is deflate 9. Smallest size, much slower, more
  RAM — Balanced stays the instant right-click default.

### Fixed
- **Progress window stuck at 100%** after instant compress: a stale
  window-show timer could resurrect the closed window. Generation
  guard + Done state + 30 s failsafe close; completion always shows
  Done then auto-closes (fast jobs still toast-only, no window).
- **Performance**: disk images (ISO/IMG/DMG/VHD/VMDK…) are now stored
  instead of deflated in ZIP (the 4.9 GB ISO case), 1 MiB IO buffers,
  TAR extract no longer lists (decompresses) the archive twice,
  zstd worker cap, throttled progress sampling.

## [0.6.0] — 2026-12-25

### Added
- **macOS and Linux builds** — DMG (Apple Silicon + Intel), AppImage
  and .deb, plus per-platform CLI downloads. Core features (compress,
  extract, browse, preview, password ZIP, split, search) work on all
  three OSes; Explorer right-click integration remains Windows-only,
  macOS builds are unsigned (right-click → Open on first launch).
- **Auto-update** — BoltArc checks GitHub Releases on launch and
  installs signature-verified updates in-app (About → Check for
  updates). Updater artifacts are signed in CI; the private key lives
  only as a GitHub Actions secret.
- **Windows 11 first menu auto-enables on install** (NSIS + MSI,
  best effort) — no more About click after installing/updating. The
  About toggle remains as repair/disable.
- **Code signing prepared (honest status: not signed yet)** —
  SignPath Foundation free open-source signing: application answers,
  code signing policy and a gated CI signing job are in the repo
  (docs/CODE-SIGNING.md). Until approval, SmartScreen may warn
  (More info → Run anyway). Azure Artifact Signing was evaluated and
  is not available to individual developers in Bangladesh.

## [0.5.2] — 2026-12-24

### Changed
- **Instant right-click actions no longer open the main BoltArc
  window** — "Compress to ZIP/TAR.ZST here" and "Extract Here / to
  new folder" run headless, WinRAR-style: fast jobs show only a
  Windows toast ("⚡ photos.zip created (12.4 MB)"); slower jobs show
  a small standalone progress window (archive name, %, current file,
  speed/ETA, Cancel) that closes itself on success. If BoltArc is
  already open, instant actions do not raise or focus it. History is
  still recorded. Normal launches and "Compress with BoltArc…" are
  unchanged.
- **Password-protected archives from right-click** ask for the
  password in the small progress window only (wrong password retries
  in the same dialog).
- **Extract collisions** (file already exists) prompt in the small
  window: **Replace** / **Skip existing** / Cancel — never a silent
  overwrite.
- **Cancel/error cleanup**: cancelling or failing an extraction now
  removes the partial files it created (no orphans); instant compress
  already removed its partial archive. Closing the progress window
  cancels the job.
- Plain-language errors for locked files ("open in another program"),
  disk full, permission denied and too-long paths, in instant actions
  and the main app. The app manifest now opts in to Windows long
  paths.
- About explains how to make BoltArc the default for `.zip` if
  Windows keeps opening it in Explorer. README screenshots refreshed
  (v0.5.2 badge).

### Notes
- After updating, re-click **About → "Enable Windows 11 right-click
  menu"** once (new signed identity package per release).

## [0.5.1] — 2026-12-24

### Added
- **One-click instant compress from right-click** — like WinRAR's
  "Add to archive": right-click files/folders → **BoltArc** submenu →
  **⚡ Compress to ZIP here** (or **Compress to TAR.ZST here**, fastest)
  and the archive is created right there in the same folder. No options
  window — just a small progress card, then a done card with the archive
  name + size and an **Open folder** button. Naming: single item keeps
  its name (`photos.zip`), multi-select uses the parent folder's name,
  collisions auto-number (`photos (2).zip`) — never silently overwrites.
  Multi-select still produces ONE archive with all files.
  **Compress with BoltArc…** in the same submenu opens the app with
  options, as before. The classic menu under "Show more options" gets
  the same three entries.
- New app args `--compress-zip-here` / `--compress-zst-here`.

### Notes
- After updating, re-click **About → "Enable Windows 11 right-click
  menu"** once (new signed identity package per release) so the first
  menu shows the new submenu. The classic menu updates with the install.

## [0.5.0] — 2026-12-24

### Added
- **Windows 11 FIRST-level right-click menu** — "Compress with BoltArc"
  (with the BoltArc icon) directly in the first right-click menu for
  files & folders, no "Show more options" step; archives
  (.zip/.tar/.tgz/.tar.gz/.tar.zst/.7z/.rar) get a "BoltArc" submenu:
  Extract Here / Extract to new folder / Open with BoltArc. All selected
  paths go to one BoltArc invocation. Implemented as a Rust
  `IExplorerCommand` COM shell extension (`boltarc_shell.dll`) plus a
  signed sparse MSIX identity package, bundled in the installer.
  Enable/disable in **About → "Enable Windows 11 right-click menu"**
  (trusts the bundled self-signed INFINISOFT TECHNOLOGY certificate for
  the current user and registers the package; no admin, nothing silent;
  uninstall removes the registration). Standalone `BoltArc-shell.msix`,
  `BoltArc.cer` and `install-win11-menu.ps1` are on the release page for
  manual setup.
- **Classic-menu fallback toggle** in About (default OFF): makes
  Windows 11 show the old full menu immediately; undo anytime.

### Notes
- The identity package is signed in CI with a self-signed certificate
  generated per release (publisher CN=INFINISOFT TECHNOLOGY); the
  private key is never committed. If Windows blocks registration,
  BoltArc shows the exact fix (certificate trust / Developer Mode).
- BoltArc remains unsigned for SmartScreen ("More info → Run anyway").

## [0.4.0] — 2026-12-24

### Added
- **Smart compress hint**: when a selection is mostly already-compressed
  media (photos/video), BoltArc says so and offers one-click
  Fast + ZIP store — nearly the same size, much quicker.
- **Duplicate detection**: identical files inside a selection are
  flagged (hash-based) with the wasted space, before you compress.
- Archive file icon in Explorer via the file associations, per-file
  SHA-256 in Browse preview, fresh light/dark screenshots in the README.

### Notes
- Windows 11 top-level (first-level) context menu entries require a
  signed sparse MSIX package with package identity. That would break
  the simple per-user NSIS install (and needs a code-signing
  certificate), so BoltArc deliberately stays with the classic menu
  under "Show more options" for now — documented, not hidden.

## [0.3.0] — 2026-12-24

### Added
- **Password-protected ZIP (AES-256)** — set a password when compressing
  to ZIP; opening/extracting/testing a locked archive asks for it, with
  a clear wrong-password error. CLI: `--password`.
- **7z and RAR extraction** — list, browse, preview, test and extract
  `.7z` / `.rar` archives (extraction only; RAR creation is proprietary
  and never implemented). Right-click entries and file associations
  cover them too.
- **Split archives** — split into 10/100/700 MB or custom-size parts
  (`name.zip.001`, `.002`, …); opening the `.001` part joins and
  extracts automatically. CLI: `--split-mb`.
- **Search inside archives** — pick a folder, BoltArc indexes every
  archive in it and finds filenames instantly, showing which archive
  contains each match; click to open it in Browse. CLI: `boltarc search`.

## [0.2.0] — 2026-12-24

### Added
- **File associations**: double-clicking `.zip`, `.tar`, `.tgz`,
  `.tar.gz` or `.tar.zst` opens the archive in BoltArc's Browse view
  (per-user; a Windows "default app" choice you made yourself still wins).
- **Extract Here** and **Extract to new folder** right-click entries on
  archives — one click, progress in the app, done toast.
- **Folder-like Browse**: breadcrumb navigation into subfolders,
  checkbox multi-select with "Extract selected", and **drag files out**
  of the archive straight into Explorer.
- **Preview without extracting**: images, text/code and PDF in a side
  panel, plus per-file SHA-256.
- **Dark theme** and **বাংলা (Bengali) UI** toggles (title bar / About),
  both remembered between launches.
- **Single-instance**: selecting many files in Explorer and choosing
  "⚡ Compress with BoltArc" now opens ONE BoltArc window with all files
  listed (previously one window per file). Same aggregation for
  Extract Here / Extract to new folder.

## [0.1.1] — 2026-12-24

### Added
- **Windows Explorer right-click menu** (per-user, no admin): 
  "⚡ Compress with BoltArc" on files, folders and folder background;
  "⚡ Extract with BoltArc" on `.zip`, `.tar`, `.tgz`, `.tar.gz` and
  `.tar.zst` archives — with the BoltArc icon. Registered by both the
  NSIS and MSI installers, removed on uninstall, and toggleable anytime
  from About → Windows Explorer. On Windows 11 the entries live under
  "Show more options" (classic menu).
- Launch arguments: `BoltArc.exe --compress <path>` / `--extract <path>`
  (bare archive paths open in Extract), so context-menu clicks land in
  the right view with the file pre-loaded. Spaces and Bengali paths OK.

## [0.1.0] — 2026-12-23

First public release. 🎉

### Added
- Desktop app (Tauri 2 + React + Rust) for Windows: Compress, Extract,
  Browse, History and About views, drag-and-drop, live progress with
  speed/ETA and cancellation.
- Formats: create **ZIP** (deflate with smart store-for-media),
  **TAR.ZST** (multithreaded zstd) and **TAR.GZ**; open, list, extract
  and test ZIP, TAR, TAR.GZ and TAR.ZST.
- Safety: zip-slip/path-traversal rejection, archive symlink skipping,
  zip-bomb size cap with ratio warnings, no overwrite without consent.
- Integrity testing (CRC/read-through) and SHA-256 checksums.
- `boltarc` CLI: `compress`, `extract`, `list`, `test`, `sha256`,
  `bench` — same engine as the app.
- Unicode/Bengali filenames, hidden files, nested folders, empty files.
- MIT license, contribution guide, CI and automated Windows releases.

[0.1.0]: https://github.com/engsiam/boltarc/releases/tag/v0.1.0

[0.1.1]: https://github.com/engsiam/boltarc/releases/tag/v0.1.1

[0.2.0]: https://github.com/engsiam/boltarc/releases/tag/v0.2.0

[0.3.0]: https://github.com/engsiam/boltarc/releases/tag/v0.3.0

[0.5.0]: https://github.com/engsiam/boltarc/releases/tag/v0.5.0
[0.4.0]: https://github.com/engsiam/boltarc/releases/tag/v0.4.0
