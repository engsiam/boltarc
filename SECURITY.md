# Security Policy

BoltArc extracts untrusted archives, so safety bugs are treated as
security bugs.

## Built-in protections

- **Zip-slip / path traversal:** every entry name is validated before any
  file is written; `..`, absolute paths and drive prefixes are rejected.
- **No archive symlinks:** symlink/hardlink entries in TAR archives are
  skipped, never created on disk.
- **Zip-bomb guard:** extraction refuses to exceed a configurable total
  size cap (default 100 GiB; CLI `--max-size-mb`), and extreme
  compression ratios surface as warnings when browsing.
- **No silent overwrite:** existing files are never replaced unless the
  user explicitly allows it.

## Reporting a vulnerability

Please **do not** open a public issue for security problems. Instead,
use GitHub's private vulnerability reporting on this repository
(Security → Report a vulnerability), or contact the maintainer at
https://github.com/engsiam.

Include: BoltArc version, OS, archive format, and a minimal sample
archive or steps that reproduce the issue. You will get an acknowledgement
as soon as possible, and credit in the release notes if you wish.

## Supported versions

Only the latest release receives security fixes.
