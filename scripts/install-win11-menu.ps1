<#
.SYNOPSIS
  Enable (or remove) BoltArc's Windows 11 FIRST-level right-click menu.

.DESCRIPTION
  The easy way is BoltArc -> About -> "Enable Windows 11 right-click
  menu". This script does the same thing by hand, for anyone who
  downloaded BoltArc-shell.msix + BoltArc.cer from the release page:

    1. Trusts BoltArc.cer for the current user (Trusted People store).
       The package is signed with a self-signed INFINISOFT TECHNOLOGY
       certificate generated in CI; Windows will not register it until
       that certificate is trusted.
    2. Registers the sparse identity package with the BoltArc install
       folder as its external location. No admin rights needed.

  Afterwards, right-clicking any file shows "Compress with BoltArc" in
  the first menu, and archives get a "BoltArc" submenu - no
  "Show more options" step. Restart Explorer (or sign out/in) if the
  entries do not appear immediately.

.PARAMETER InstallDir
  Folder containing BoltArc.exe, boltarc_shell.dll, BoltArc-shell.msix
  and BoltArc.cer. Default: the folder this script is in.

.PARAMETER Remove
  Unregister the package instead (the classic "Show more options" menu
  keeps working either way).
#>
param(
    [string]$InstallDir = $PSScriptRoot,
    [switch]$Remove
)
$ErrorActionPreference = "Stop"

if ($Remove) {
    Get-AppxPackage -Name "INFINISOFT.BoltArc.Shell" | Remove-AppxPackage
    Write-Host "BoltArc Windows 11 menu removed."
    return
}

$msix = Join-Path $InstallDir "BoltArc-shell.msix"
$cer = Join-Path $InstallDir "BoltArc.cer"
foreach ($file in @($msix, $cer, (Join-Path $InstallDir "boltarc_shell.dll"), (Join-Path $InstallDir "BoltArc.exe"))) {
    if (-not (Test-Path $file)) { throw "Missing $file - run this from the BoltArc install folder." }
}

Import-Certificate -FilePath $cer -CertStoreLocation "Cert:\CurrentUser\TrustedPeople" | Out-Null
# Re-registering the same version fails; remove any older registration first.
Get-AppxPackage -Name "INFINISOFT.BoltArc.Shell" | Remove-AppxPackage -ErrorAction SilentlyContinue
Add-AppxPackage -Path $msix -ExternalLocation $InstallDir -ForceApplicationShutdown
Write-Host "Done. Right-click any file: 'Compress with BoltArc' is in the first menu."
Write-Host "If it does not appear yet, restart Windows Explorer or sign out and back in."
