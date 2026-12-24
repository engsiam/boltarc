# SignPath Foundation application — ready to submit (maintainer only)

Submit personally at https://signpath.org/apply (identity + MFA are yours;
nobody can submit this for you). Copy/paste answers:

- **Project name:** BoltArc
- **Description:** A fast, free, open-source archive manager for Windows,
  macOS and Linux (Rust + Tauri + React). ZIP, TAR.ZST, TAR.GZ, 7Z/RAR
  extraction, AES-256 password ZIP, split archives, search inside archives,
  Windows Explorer right-click integration. No ads, no telemetry, no nagware.
- **Repository:** https://github.com/engsiam/boltarc
- **License:** MIT (OSI-approved), see LICENSE
- **Download/releases:** https://github.com/engsiam/boltarc/releases
- **Artifacts to sign:** `BoltArc_*_x64-setup.exe` (NSIS) and
  `BoltArc_*_x64_en-US.msi` from each tagged GitHub release, built by the
  public GitHub Actions workflow `.github/workflows/release.yml`.
- **Build system:** GitHub Actions (GitHub-hosted runners only).
- **Team/roles:** Md. Shohrab Hossain — author, reviewer, approver.
  MFA enabled on GitHub (enable on SignPath too when creating the account).
- **Code signing policy:** docs/CODE-SIGNING.md in this repository
  (linked from README). Only CI-built tagged-release artifacts are signed.

After approval:
1. Install the SignPath GitHub App on engsiam/boltarc.
2. In SignPath: create project slug `boltarc`, artifact configuration
   `windows-installers` (zip containing setup.exe + msi), signing policy
   `release-signing` bound to the Foundation certificate, GitHub as
   trusted build system.
3. Create a CI API token (submitter) → GitHub secret `SIGNPATH_API_TOKEN`;
   set repository variable `SIGNPATH_ORGANIZATION_ID`. The gated
   `sign-windows` job in release.yml then signs every release
   (you approve each release in SignPath — Foundation requirement).
4. Add attribution to README/release notes: "Free code signing provided
   by SignPath.io, certificate by SignPath Foundation".
