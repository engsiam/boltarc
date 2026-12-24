# Changelog

All notable changes to BoltArc are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/).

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

[0.4.0]: https://github.com/engsiam/boltarc/releases/tag/v0.4.0
