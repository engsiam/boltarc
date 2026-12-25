<div align="center">

<img src="docs/icon-1024.png" width="112" alt="BoltArc logo" />

# BoltArc ⚡

### A fast, free, open-source archive manager for Windows, macOS and Linux.

**ZIP · TAR.ZST · TAR.GZ · 7Z — compress, extract, browse, verify.**
No ads. No nagware. No “please buy” popups. MIT licensed, forever free.

[![CI](https://github.com/engsiam/boltarc/actions/workflows/ci.yml/badge.svg)](https://github.com/engsiam/boltarc/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/engsiam/boltarc)](https://github.com/engsiam/boltarc/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-amber.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

[**⬇ Download**](https://github.com/engsiam/boltarc/releases/latest) · Windows · macOS · Linux ·
[Report a bug](https://github.com/engsiam/boltarc/issues/new?template=bug_report.md) ·
[Contribute](CONTRIBUTING.md)

<img src="docs/demo.gif" width="860" alt="BoltArc demo: right-click, one click, ZIP created" />

<img src="docs/progress-running.png" width="560" alt="BoltArc progress window: pause/resume, minimize, live speed and ETA" />

<img src="docs/screenshot.png" width="860" alt="BoltArc compress view (light)" />

<img src="docs/screenshot-dark-bn.png" width="860" alt="BoltArc dark theme with Bengali UI" />

*Light theme (English) and dark theme (বাংলা) — toggles in the title bar.*

</div>

## Why BoltArc?

You know the ritual: right-click → wait for a bloated archiver to open →
dismiss the “buy premium” popup → finally zip your files. BoltArc is the
opposite:

- **Instant startup, tiny footprint.** A Tauri + Rust app, not a bundled
  browser or a 200 MB installer.
- **Genuinely fast formats.** **TAR.ZST** compresses with multithreaded
  [zstd](https://facebook.github.io/zstd/) across every CPU core. ZIP
  mode is smart too: photos, video and other already-compressed media
  are *stored*, not wastefully re-deflated, while text is deflated —
  that is where most of the waiting usually goes.
- **Safe by default.** Zip-slip/path-traversal entries are rejected
  before a single byte is written, archive symlinks are never created,
  a zip-bomb size cap guards extraction, and existing files are never
  overwritten without your explicit say-so.
- **Honest and free.** No ads, no trials, no feature locks, no telemetry.
  Open source under MIT — read the code, fork it, ship it.

## Download

| File | What it is |
| --- | --- |
| File | What it is |
| --- | --- |
| `BoltArc_*_x64-setup.exe` | **Windows, recommended.** Per-user installer, no admin. Windows 11 first right-click menu enables itself on install. |
| `BoltArc_*_x64_en-US.msi` | Windows MSI for managed/enterprise deployment (also auto-enables the Win11 menu, best effort). |
| `BoltArc_*_universal.dmg` | **macOS** (Universal — Apple Silicon + Intel). Unsigned: first launch right-click the app → Open. |
| `BoltArc_*_amd64.AppImage` / `BoltArc_*_amd64.deb` | **Linux.** |
| `boltarc-cli-*` | Standalone `boltarc` command-line tool for your platform. |
| `BoltArc-shell.msix` + `BoltArc.cer` | Windows 11 first-menu identity package + public certificate (bundled in the installer; standalone copies for manual setup). |

Get them from the [latest release](https://github.com/engsiam/boltarc/releases/latest).
Windows 10/11 (64-bit, WebView2 preinstalled on Windows 11), macOS 11+,
or a current Linux desktop.

**Auto-update:** BoltArc checks GitHub Releases on launch and offers
signature-verified updates in-app (About → Check for updates).

> **SmartScreen (honest):** Windows installers are not yet
> Authenticode-signed, so SmartScreen may warn on first install
> (More info → Run anyway). Free signing via the SignPath Foundation
> is prepared — see [docs/CODE-SIGNING.md](docs/CODE-SIGNING.md).
> Code signing policy: only CI-built tagged-release artifacts are
> submitted for signing; locally built binaries are never signed.

> **Windows 11 FIRST right-click menu:** since v0.6.0 the installer
> enables it automatically — just install and right-click. The
> **"BoltArc" submenu** (with the BoltArc icon) sits
> directly in the first right-click menu, no "Show more options" step.
> For files & folders: **⚡ Compress to ZIP here** and **Compress to
> TAR.ZST here** create the archive right there in one click — no
> options window, named after your selection, auto-numbered instead of
> overwriting — plus **Compress with BoltArc…** to open the app with
> options. Archives get Extract Here / Extract to new folder / Open
> with BoltArc. Selecting many files makes ONE archive with all of
> them. About → "Enable Windows 11 right-click menu" remains as a
> repair/disable toggle if registration ever fails (e.g. sideloading
> policy); install itself never fails because of it.
>
> How it works, honestly: Windows 11 only allows first-menu entries from
> apps with package identity, so enabling trusts the bundled
> **INFINISOFT TECHNOLOGY** certificate for your user account and
> registers a tiny signed identity package (`BoltArc-shell.msix`, a
> sparse MSIX built in CI with a self-signed certificate generated per
> release — the private key is never committed) pointing at your install
> folder. Nothing is enabled silently; disable it anytime in About, and
> uninstalling BoltArc removes the registration. If the entries don't
> appear immediately, restart Explorer or sign out/in. If Windows blocks
> registration, BoltArc shows the exact step (usually Settings → Privacy
> & security → For developers → Developer Mode). The classic menu under
> "Show more options" keeps working either way, and About also has an
> optional **classic-menu-everywhere** toggle (default off).
>
> BoltArc itself is unsigned, so SmartScreen may warn on first run of the
> installer ("More info → Run anyway") — same as before.

## Features

- **Compress** files & folders (drag-and-drop) to ZIP, TAR.ZST, TAR.GZ
  or **7Z (LZMA2)** with Fast / Balanced / Max levels, live speed +
  ETA, **pause/resume**, and cancellation. Max is a true maximum:
  zstd level 19 + long-distance matching, LZMA2 preset 9 with a
  64 MiB dictionary — smallest size, much slower, more RAM.
- **Extract** ZIP, TAR, TAR.GZ, TAR.ZST, **7z and RAR** with pre-flight
  safety checks (extraction only for RAR; RAR creation is proprietary).
- **Password-protected ZIP (AES-256)**, **split archives**
  (`name.zip.001` parts, auto-join on open), and **search inside
  archives** — find which archive in a folder contains a file.
- **Browse** any archive without extracting: sizes, packed sizes, ratios,
  instant filtering.
- **Verify** integrity (CRC / read-through) and compute **SHA-256**
  checksums.
- **History** of your recent work, stored only on your PC.
- **One-click instant ZIP from right-click** — "⚡ Compress to ZIP here"
  (or TAR.ZST) in the BoltArc submenu creates the archive in the same
  folder immediately, WinRAR-style, **without opening the main
  window**: fast jobs end with a Windows toast, slower ones show a
  draggable progress window (pause/resume, minimize, live
  speed/ETA, Done state with Open folder) that auto-closes.
  Extract Here works the same way, with small password and
  replace/skip prompts when needed. Smart naming, never silently
  overwrites, partial files cleaned up on cancel.
- **Explorer right-click menu, Windows 11 first level** — enable once in
  About and the "BoltArc" submenu (with icon) is in the FIRST
  right-click menu for files & folders and archives (Extract Here /
  Extract to new folder / Open with BoltArc). The classic entries under
  "Show more options" remain as a fallback, plus an optional
  classic-menu-everywhere toggle. Double-clicking an archive opens it
  in Browse.
- **Browse like a folder** — breadcrumb navigation, multi-select
  extract, drag files straight out to Explorer, and preview images,
  text/code and PDF without extracting.
- **Dark theme + বাংলা UI** — toggles in the title bar, remembered.
- **Smart hints** — media-heavy selections get a Fast + ZIP suggestion;
  duplicate files in a selection are flagged before compressing.
- **Unicode done right** — Bengali, emoji and accented filenames,
  hidden files, nested folders and empty files all round-trip losslessly.
- **CLI included** for scripts and power users (below).

### Formats

| Format | Create | Extract / Browse / Test | Notes |
| --- | :---: | :---: | --- |
| ZIP | ✅ | ✅ | Universal; media stored, text deflated |
| TAR.ZST | ✅ | ✅ | Multithreaded zstd — fastest, smallest |
| TAR.GZ | ✅ | ✅ | Classic gzip compatibility |
| TAR | ✅ | ✅ | Uncompressed container |
| 7Z | ✅ | ✅ | LZMA2; Max = preset 9 + 64 MiB dictionary |
| RAR | — | ✅ | RAR *creation* is proprietary and will never be implemented; extraction supported |

## Benchmarks (honest ones)

Measured 23 Dec 2026 on a small Linux dev container (1.5 vCPU) with a
generated **66.2 MiB mixed dataset** (73 files: ~37 MiB of text/logs/source,
20 MiB of incompressible photo-like data, 5 MiB semi-compressible binary,
plus a Bengali-named file). Your machine will differ — run `boltarc bench`
on your own files.

| Format / level | Time | Archive size | % of original |
| --- | ---: | ---: | ---: |
| **TAR.ZST / Fast** | **0.09 s** | 24.4 MB | 36.9% |
| ZIP / Fast | 0.15 s | 26.3 MB | 39.7% |
| **TAR.ZST / Balanced** | **0.18 s** | 24.3 MB | 36.7% |
| TAR.ZST / Max | 1.35 s | **23.4 MB** | **35.3%** |
| ZIP / Balanced | 2.00 s | 24.5 MB | 36.9% |
| ZIP / Max | 4.96 s | 24.3 MB | 36.7% |
| TAR.GZ / Balanced | 3.01 s | 24.5 MB | 36.9% |
| System `zip -r` (default) | 2.38 s | 24.4 MB | 36.9% |
| System `zip -1 -r` (fastest) | 1.34 s | 25.9 MB | 39.2% |

The pattern to notice: **TAR.ZST / Balanced matched the best ZIP size in
about 1/11th of ZIP Balanced's time** on this dataset, and ZIP / Fast
(storing media instead of re-deflating it) beat `zip -1` by ~9× while
producing a similar-sized archive. Extraction of the TAR.ZST archive took
0.10 s and round-tripped byte-identical (`diff -r` clean).


### v0.6.1 optimization + Max level (measured 25 Dec 2026, same container)

Median of 3 runs, release CLI, before = v0.6.0 binary, after = v0.6.1.
Disk IO on this container is slow (~35 MB/s), so big-file times are
IO-bound; ratios are the honest part.

| Case | Before | After | Size |
| --- | ---: | ---: | ---: |
| Incompressible ISO 256 MiB → ZIP Balanced | 12.05 s | **4.53 s** | 256.0 MiB both |
| ISO with zero regions 512 MiB → ZIP Balanced | 23.09 s | 24.01 s | 448.3 MiB both |
| Mixed folder ~56 MiB → TAR.ZST Balanced | 0.18 s | **0.14 s** | 24.7 MiB both |
| Mixed folder → TAR.ZST **Max** (zstd 19 + long mode) | — | 15.06 s | **24.1 MiB** |
| Mixed folder → 7Z Balanced (LZMA2 preset 5) | — | 22.82 s | 24.9 MiB |
| Mixed folder → 7Z **Max** (preset 9, 64 MiB dict) | — | 48.16 s | **24.8 MiB** |
| Mixed folder → ZIP Max (deflate 9) | — | 1.29 s | 27.3 MiB |

Disk images are sample-tested: incompressible payloads (like a Windows
ISO's WIM) are stored instead of deflated — ~2.7× faster above — while
images with real compressible regions still deflate to the same size
as before. Max level trades a lot of time for a few % smaller on this
mostly-incompressible corpus; on text-heavy data the gap is larger.
7Z is the slowest creator here — TAR.ZST remains the recommendation.

Run the same test on your own files — the CLI has it built in:

```powershell
boltarc bench C:\path\to\your-folder
```

We do not publish “×N faster than \<other archiver\>” claims: without the
same machine, dataset and settings, those numbers are marketing, not
engineering. What we can say: zstd multithreading and store-for-media
remove the two biggest wastes in everyday archiving, and you can measure
the result yourself in seconds.

## CLI

```powershell
boltarc compress photos\ notes.txt -o backup.tar.zst     # format from extension
boltarc compress project\ -o release.zip --level fast
boltarc list backup.tar.zst
boltarc test backup.zip                                   # integrity check
boltarc extract backup.zip -d .\restored
boltarc sha256 backup.tar.zst
boltarc bench .\some-folder                               # compare every format
```

## Build from source

Requirements: Rust (stable), Node 20+.

```bash
git clone https://github.com/engsiam/boltarc.git
cd boltarc

cargo test --workspace          # core engine + CLI tests
npm install
npm run tauri dev               # run the desktop app
npm run tauri build             # build installers
```

Architecture: `crates/boltarc-core` is the pure, UI-free Rust engine
(shared by app and CLI); `src-tauri` is a thin Tauri shell; `src` is the
React UI. See [CONTRIBUTING.md](CONTRIBUTING.md) for the full tour.

## Roadmap

- [x] 7z extraction (v0.3.0)
- [x] RAR extraction (v0.3.0; creation is proprietary — never)
- [x] Password-protected ZIP AES-256 (v0.3.0)
- [x] Split archives (v0.3.0)
- [x] Windows Explorer context menu + file associations (v0.1.1–v0.2.0)
- [x] Dark theme (v0.2.0)
- [x] Translations — Bengali first 🇧🇩 (v0.2.0)
- [ ] macOS & Linux builds

Want one of these? [Open an issue](https://github.com/engsiam/boltarc/issues)
or grab a [`good first issue`](https://github.com/engsiam/boltarc/labels/good%20first%20issue)
and build it — first-time contributors are mentored, not gatekept.

## Contributing

Bug reports, translations, docs, code — all welcome. Start with
[CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md). Security issues: see
[SECURITY.md](SECURITY.md).

## Author

**Md. Shohrab Hossain** — INFINISOFT TECHNOLOGY
[infinisoftech.com](https://infinisoftech.com) ·
[github.com/engsiam](https://github.com/engsiam)

BoltArc is the first of a series of fast, free, open-source Rust desktop
tools. Star the repo to follow along ⭐

## License

[MIT](LICENSE) © 2026 Md. Shohrab Hossain / INFINISOFT TECHNOLOGY
