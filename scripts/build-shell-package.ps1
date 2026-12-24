<#
.SYNOPSIS
  Build the BoltArc Windows 11 first-level context-menu payload:
  boltarc_shell.dll + BoltArc-shell.msix (sparse identity package,
  signed) + BoltArc.cer (public certificate users trust once).

.DESCRIPTION
  Run on Windows (CI release job, or a dev machine with the Windows SDK).
  The signing certificate is SELF-SIGNED and generated fresh on every
  run with publisher "CN=INFINISOFT TECHNOLOGY" (matching
  shell/AppxManifest.xml). The private key (.pfx) exists only in a temp
  folder during this script and is deleted; it is never committed.
  Users enable the menu in BoltArc -> About, which imports BoltArc.cer
  into CurrentUser\TrustedPeople and registers the package with
  Add-AppxPackage -ExternalLocation <install folder>.

.PARAMETER OutDir
  Where boltarc_shell.dll, BoltArc-shell.msix and BoltArc.cer are placed.
  Default: src-tauri\shell-payload (bundled into the installers).
#>
param(
    [string]$OutDir = (Join-Path $PSScriptRoot "..\src-tauri\shell-payload")
)
$ErrorActionPreference = "Stop"
$repo = Resolve-Path (Join-Path $PSScriptRoot "..")
$OutDir = [System.IO.Path]::GetFullPath($OutDir)
New-Item -ItemType Directory -Force $OutDir | Out-Null

function Find-SdkTool([string]$Name) {
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
    $found = Get-ChildItem $kits -Recurse -Filter $Name -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match "\\x64\\" } |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $found) { throw "$Name not found - install the Windows 10/11 SDK." }
    return $found.FullName
}
$makeappx = Find-SdkTool "makeappx.exe"
$signtool = Find-SdkTool "signtool.exe"
Write-Host "makeappx: $makeappx"
Write-Host "signtool: $signtool"

# 1. Build the IExplorerCommand shell extension DLL.
Push-Location $repo
try {
    cargo build --release -p boltarc-shell
    if ($LASTEXITCODE -ne 0) { throw "cargo build -p boltarc-shell failed" }
} finally { Pop-Location }
$dll = Join-Path $repo "target\release\boltarc_shell.dll"
if (-not (Test-Path $dll)) { throw "boltarc_shell.dll not produced at $dll" }
Copy-Item $dll (Join-Path $OutDir "boltarc_shell.dll") -Force

# 2. Validate + stage the sparse package (manifest + logo assets only;
#    /nv because BoltArc.exe and the DLL live in the external location).
$manifest = Join-Path $repo "shell\AppxManifest.xml"
[xml](Get-Content $manifest -Raw) | Out-Null
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("boltarc-shell-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force (Join-Path $stage "Assets") | Out-Null
Copy-Item $manifest (Join-Path $stage "AppxManifest.xml")
Copy-Item (Join-Path $repo "src-tauri\icons\128x128.png") (Join-Path $stage "Assets\Square150x150Logo.png")
Copy-Item (Join-Path $repo "src-tauri\icons\32x32.png") (Join-Path $stage "Assets\Square44x44Logo.png")

$msix = Join-Path $OutDir "BoltArc-shell.msix"
& $makeappx pack /o /nv /h SHA256 /d $stage /p $msix
if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed" }

# 3. Self-signed signing certificate, generated per release.
#    Subject MUST equal the manifest Publisher.
$cert = New-SelfSignedCertificate -Type Custom `
    -Subject "CN=INFINISOFT TECHNOLOGY" `
    -KeyUsage DigitalSignature `
    -FriendlyName "BoltArc Shell (INFINISOFT TECHNOLOGY)" `
    -CertStoreLocation "Cert:\CurrentUser\My" `
    -NotAfter (Get-Date).AddYears(5) `
    -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
$pfx = Join-Path $stage "boltarc-shell.pfx"
$password = ConvertTo-SecureString ([guid]::NewGuid().ToString()) -AsPlainText -Force
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $password | Out-Null
Export-Certificate -Cert $cert -FilePath (Join-Path $OutDir "BoltArc.cer") | Out-Null

# 4. Sign the package, then destroy the private key material.
$plain = [System.Net.NetworkCredential]::new("", $password).Password
& $signtool sign /fd SHA256 /f $pfx /p $plain $msix
$signExit = $LASTEXITCODE
Remove-Item $pfx -Force -ErrorAction SilentlyContinue
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item ("Cert:\CurrentUser\My\" + $cert.Thumbprint) -ErrorAction SilentlyContinue
if ($signExit -ne 0) { throw "signtool sign failed" }

Get-ChildItem $OutDir | ForEach-Object { Write-Host ("payload: {0} ({1} bytes)" -f $_.Name, $_.Length) }
