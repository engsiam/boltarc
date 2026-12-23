# Changelog

All notable changes to BoltArc are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/).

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
