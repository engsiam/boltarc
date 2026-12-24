# SignPath configuration
Artifact configuration `windows-installers`: ZIP archive containing
`BoltArc_*_x64-setup.exe` and `BoltArc_*_x64_en-US.msi`, each
Authenticode-signed (deep signing of nested BoltArc.exe/boltarc_shell.dll
recommended). Signing policy `release-signing` uses the SignPath
Foundation certificate. See docs/CODE-SIGNING.md and
docs/SIGNPATH-APPLICATION.md. The workflow job is gated on the
SIGNPATH_ORGANIZATION_ID repository variable.
