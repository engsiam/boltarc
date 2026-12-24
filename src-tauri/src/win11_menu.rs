//! Windows 11 FIRST-level right-click menu + classic-menu fallback.
//!
//! The first-level menu comes from a sparse MSIX identity package
//! (`BoltArc-shell.msix`, built/signed in CI — see
//! `scripts/build-shell-package.ps1`) registered with the install folder
//! as its external location, plus the `boltarc_shell.dll`
//! IExplorerCommand extension sitting next to `BoltArc.exe`. Enabling is
//! an explicit user action here in About: it trusts the bundled
//! self-signed `BoltArc.cer` for the current user and registers the
//! package. Nothing is installed silently, and no admin rights are used.
//!
//! The classic-menu fallback is the well-known per-user registry tweak
//! that makes Windows 11 show the old full menu immediately (so the
//! classic BoltArc verbs appear without "Show more options"). Default
//! OFF, only ever set when the user toggles it here, fully undoable.

use serde::Serialize;

pub const PACKAGE_NAME: &str = "INFINISOFT.BoltArc.Shell";
pub const CLASSIC_MENU_KEY: &str =
    r"HKCU\Software\Classes\CLSID\{86ca1eaa-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";

#[derive(Debug, Serialize)]
pub struct Win11MenuStatus {
    pub supported: bool,
    /// Sparse package registered -> first-level menu active.
    pub win11_enabled: bool,
    /// boltarc_shell.dll + BoltArc-shell.msix + BoltArc.cer next to the exe.
    pub payload_present: bool,
    /// Classic full menu tweak active.
    pub classic_menu: bool,
}

/// Single-quote a string for PowerShell.
pub fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn enable_script(install_dir: &str) -> String {
    let msix = ps_quote(&format!(r"{install_dir}\BoltArc-shell.msix"));
    let cer = ps_quote(&format!(r"{install_dir}\BoltArc.cer"));
    let dir = ps_quote(install_dir);
    format!(
        "$ErrorActionPreference='Stop'; \
         Import-Certificate -FilePath {cer} -CertStoreLocation 'Cert:\\CurrentUser\\TrustedPeople' | Out-Null; \
         Get-AppxPackage -Name '{PACKAGE_NAME}' | Remove-AppxPackage -ErrorAction SilentlyContinue; \
         Add-AppxPackage -Path {msix} -ExternalLocation {dir} -ForceApplicationShutdown; \
         'OK'"
    )
}

pub fn disable_script() -> String {
    format!(
        "$ErrorActionPreference='Stop'; \
         Get-AppxPackage -Name '{PACKAGE_NAME}' | Remove-AppxPackage; 'OK'"
    )
}

pub fn status_script() -> String {
    format!(
        "$p = Get-AppxPackage -Name '{PACKAGE_NAME}'; \
         if ($p) {{ 'REGISTERED ' + $p.PackageFullName }} else {{ 'NOT-REGISTERED' }}"
    )
}

/// Turn raw PowerShell failure output into the exact next step for the
/// user. The raw tail is kept so nothing is hidden.
pub fn guidance_for_error(output: &str) -> String {
    let lower = output.to_lowercase();
    let hint = if lower.contains("0x800b0109")
        || lower.contains("cert_e_untrustedroot")
        || lower.contains("certificate") && lower.contains("trust")
    {
        "Windows does not trust the BoltArc certificate yet. It should have been \
         imported automatically - try again, and if a certificate prompt appears, \
         choose to install/trust it for the current user."
    } else if lower.contains("0x80073cf3")
        || lower.contains("developer")
        || lower.contains("sideload")
        || lower.contains("0x80073d2b")
    {
        "Windows blocked sideloading. Open Settings > Privacy & security > \
         For developers, turn ON Developer Mode, then try again."
    } else if lower.contains("0x80073cf9")
        || lower.contains("already installed")
        || lower.contains("same version")
    {
        "An older BoltArc menu package is still registered. Disable the menu, \
         restart BoltArc, then enable it again."
    } else if lower.contains("access is denied") || lower.contains("0x80070005") {
        "Windows denied access. Close File Explorer windows and try again; \
         no administrator rights should be needed."
    } else {
        "Registering the Windows 11 menu package failed. The classic menu under \
         \"Show more options\" still works; details below."
    };
    let tail: String = output
        .lines()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    if tail.trim().is_empty() {
        hint.to_string()
    } else {
        format!("{hint}\n\n{tail}")
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        disable_script, enable_script, guidance_for_error, status_script, Win11MenuStatus,
        CLASSIC_MENU_KEY,
    };
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run(program: &str, args: &[&str]) -> (bool, String) {
        match Command::new(program)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(out) => {
                let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                (out.status.success(), text)
            }
            Err(e) => (false, format!("could not run {program}: {e}")),
        }
    }

    fn powershell(script: &str) -> (bool, String) {
        run(
            "powershell",
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ],
        )
    }

    fn install_dir() -> Option<PathBuf> {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.to_path_buf()))
    }

    fn payload_present() -> bool {
        let Some(dir) = install_dir() else {
            return false;
        };
        // Real payload files are far larger than the empty placeholders
        // committed for local builds; treat tiny files as missing.
        ["boltarc_shell.dll", "BoltArc-shell.msix", "BoltArc.cer"]
            .iter()
            .all(|name| {
                std::fs::metadata(dir.join(name))
                    .map(|m| m.len() > 1024)
                    .unwrap_or(false)
            })
    }

    fn classic_menu() -> bool {
        let (ok, out) = run("reg", &["query", CLASSIC_MENU_KEY, "/ve"]);
        // The tweak is an EMPTY default value on InprocServer32.
        ok && out
            .lines()
            .any(|line| line.contains("REG_SZ") && line.trim_end().ends_with("REG_SZ"))
    }

    pub fn status() -> Win11MenuStatus {
        let (_, out) = powershell(&status_script());
        Win11MenuStatus {
            supported: true,
            win11_enabled: out.contains("REGISTERED") && !out.contains("NOT-REGISTERED"),
            payload_present: payload_present(),
            classic_menu: classic_menu(),
        }
    }

    pub fn set_win11(enabled: bool) -> Result<Win11MenuStatus, String> {
        if enabled {
            if !payload_present() {
                return Err(
                    "The Windows 11 menu files (boltarc_shell.dll, BoltArc-shell.msix, \
                     BoltArc.cer) are missing next to BoltArc.exe. Install the latest \
                     BoltArc setup from GitHub releases, then try again."
                        .into(),
                );
            }
            let dir = install_dir()
                .ok_or("could not locate the BoltArc install folder")?
                .to_string_lossy()
                .to_string();
            let (ok, out) = powershell(&enable_script(&dir));
            if !ok {
                return Err(guidance_for_error(&out));
            }
        } else {
            let (ok, out) = powershell(&disable_script());
            if !ok {
                return Err(guidance_for_error(&out));
            }
        }
        Ok(status())
    }

    pub fn set_classic(enabled: bool) -> Result<Win11MenuStatus, String> {
        let (ok, out) = if enabled {
            run(
                "reg",
                &[
                    "add",
                    CLASSIC_MENU_KEY,
                    "/ve",
                    "/t",
                    "REG_SZ",
                    "/d",
                    "",
                    "/f",
                ],
            )
        } else {
            // Remove the whole CLSID key we created (undo).
            let parent = CLASSIC_MENU_KEY
                .rsplit_once('\\')
                .map(|(p, _)| p)
                .unwrap_or(CLASSIC_MENU_KEY);
            run("reg", &["delete", parent, "/f"])
        };
        if !ok && enabled {
            return Err(guidance_for_error(&out));
        }
        Ok(status())
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::Win11MenuStatus;

    pub fn status() -> Win11MenuStatus {
        Win11MenuStatus {
            supported: false,
            win11_enabled: false,
            payload_present: false,
            classic_menu: false,
        }
    }

    pub fn set_win11(_enabled: bool) -> Result<Win11MenuStatus, String> {
        Err("Windows 11 menu is a Windows feature".into())
    }

    pub fn set_classic(_enabled: bool) -> Result<Win11MenuStatus, String> {
        Err("Classic menu tweak is a Windows feature".into())
    }
}

pub fn status() -> Win11MenuStatus {
    imp::status()
}

pub fn set_win11(enabled: bool) -> Result<Win11MenuStatus, String> {
    imp::set_win11(enabled)
}

pub fn set_classic(enabled: bool) -> Result<Win11MenuStatus, String> {
    imp::set_classic(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enable_script_trusts_cert_then_registers_external_location() {
        let script = enable_script(r"C:\Users\Shohrab\AppData\Local\BoltArc");
        assert!(script.contains("Import-Certificate"));
        assert!(script.contains("Cert:\\CurrentUser\\TrustedPeople"));
        assert!(script.contains("Add-AppxPackage"));
        assert!(script.contains(r"-ExternalLocation 'C:\Users\Shohrab\AppData\Local\BoltArc'"));
        assert!(script.contains("BoltArc-shell.msix"));
        // Cert import must come before registration.
        assert!(script.find("Import-Certificate") < script.find("Add-AppxPackage"));
    }

    #[test]
    fn ps_quote_escapes_single_quotes_and_spaces() {
        assert_eq!(ps_quote(r"C:\My Apps\BoltArc"), r"'C:\My Apps\BoltArc'");
        assert_eq!(ps_quote(r"C:\O'Brien\BoltArc"), r"'C:\O''Brien\BoltArc'");
    }

    #[test]
    fn guidance_maps_known_failures_to_exact_steps() {
        assert!(
            guidance_for_error("Deployment failed 0x800B0109 CERT_E_UNTRUSTEDROOT")
                .contains("certificate")
        );
        assert!(guidance_for_error("error 0x80073CF3 developer mode").contains("Developer Mode"));
        assert!(guidance_for_error("package already installed same version")
            .contains("Disable the menu"));
        assert!(guidance_for_error("Access is denied 0x80070005").contains("denied"));
        let generic = guidance_for_error("something odd\nline two");
        assert!(generic.contains("Show more options"));
        assert!(generic.contains("line two")); // raw detail preserved
    }

    #[test]
    fn disable_and_status_scripts_target_the_package() {
        assert!(disable_script().contains("Remove-AppxPackage"));
        assert!(disable_script().contains(PACKAGE_NAME));
        assert!(status_script().contains("Get-AppxPackage"));
        assert!(CLASSIC_MENU_KEY.contains("86ca1eaa-34aa-4e8b-a509-50c905bae2a2"));
    }
}
