# Code signing — BoltArc

## Current status (honest)
Windows installers are **not yet Authenticode-signed**. Windows SmartScreen
may show "Windows protected your PC" on first install — click
**More info → Run anyway**. The app itself is built entirely in public
GitHub Actions from this repository; you can verify every release's build log.

## Free route in progress: SignPath Foundation
BoltArc qualifies for free open-source code signing by the
[SignPath Foundation](https://signpath.org/): MIT license (OSI-approved),
public repository, actively maintained, already released in the exact form
to be signed, functionality documented in the README, automated GitHub
Actions builds. The release workflow already contains a gated
`sign-windows` job (`signpath/github-action-submit-signing-request@v2`)
that activates once the application is approved and the `SIGNPATH_*`
secret/variable are configured. Every Foundation-signed release also needs
manual approval by the named approver in SignPath.

Application answers are prepared in `docs/SIGNPATH-APPLICATION.md` for the
maintainer (Md. Shohrab Hossain) to submit personally at
https://signpath.org/apply — identity/MFA steps must be done by him.

Once approved, this page and the README will carry the required attribution:
"Free code signing provided by SignPath.io, certificate by SignPath Foundation".

## Code signing policy
- Only artifacts built by GitHub Actions from tagged releases of this public
  repository are submitted for signing. Locally built binaries are never signed.
- Roles: Author/Reviewer/Approver — Md. Shohrab Hossain (maintainer).
  External contributions are reviewed before merge; team members use MFA
  on GitHub and SignPath.
- The Windows 11 shell-menu sparse package is separately signed with a
  self-signed INFINISOFT TECHNOLOGY certificate generated in CI; the
  installer trusts it for the current user only so Explorer can load the
  first-menu extension. That is unrelated to Authenticode signing above.

## Paid alternative considered
Azure Artifact Signing (formerly Trusted Signing): Basic $9.99/month
(5,000 signatures). Not usable here: publicly trusted certificates are
limited to organizations in US/Canada/EU/UK/AU/NZ/JP/KR/SG/CH/NO/IL and
individual developers in US/Canada only — Bangladesh is not eligible.
macOS notarization would need the Apple Developer Program ($99/year);
until then macOS builds are unsigned (right-click → Open on first launch).
