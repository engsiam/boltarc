//! Windows Explorer right-click menu (per-user, HKCU — no admin needed).
//!
//! The installers register these verbs too (NSIS hooks in `nsis/hooks.nsh`,
//! WiX fragment in `wix/context-menu.wxs` — keep all three in sync). This
//! module lets the app itself add/remove them, which covers portable/MSI
//! users and anyone who wants the menu without reinstalling.
//!
//! Archive verbs live under `SystemFileAssociations\<ext>` so they appear
//! no matter which app is the default for that extension. `.tar.gz` /
//! `.tar.zst` are covered by their final extension (`.gz` / `.zst`).
//!
//! Note: on Windows 11, classic registry verbs appear under
//! "Show more options" (Shift+F10). The FIRST-level menu is handled by
//! the sparse MSIX package + boltarc_shell.dll (see `win11_menu`).

use serde::Serialize;

/// One shell verb: key suffix under `HKCU\Software\Classes`, menu label,
/// and the command argument (`%1` = clicked item, `%V` = folder background).
pub struct Verb {
    pub key: &'static str,
    pub label: &'static str,
    pub arg: &'static str,
    pub placeholder: &'static str,
}

pub const VERBS: &[Verb] = &[
    Verb {
        key: r"*\shell\BoltArcCompressZipHere",
        label: "⚡ Compress to ZIP here",
        arg: "--compress-zip-here",
        placeholder: "%1",
    },
    Verb {
        key: r"*\shell\BoltArcCompressZstHere",
        label: "Compress to TAR.ZST here",
        arg: "--compress-zst-here",
        placeholder: "%1",
    },
    Verb {
        key: r"*\shell\BoltArcCompress",
        label: "Compress with BoltArc…",
        arg: "--compress",
        placeholder: "%1",
    },
    Verb {
        key: r"Directory\shell\BoltArcCompressZipHere",
        label: "⚡ Compress to ZIP here",
        arg: "--compress-zip-here",
        placeholder: "%1",
    },
    Verb {
        key: r"Directory\shell\BoltArcCompressZstHere",
        label: "Compress to TAR.ZST here",
        arg: "--compress-zst-here",
        placeholder: "%1",
    },
    Verb {
        key: r"Directory\shell\BoltArcCompress",
        label: "Compress with BoltArc…",
        arg: "--compress",
        placeholder: "%1",
    },
    Verb {
        key: r"Directory\Background\shell\BoltArcCompressZipHere",
        label: "⚡ Compress this folder to ZIP here",
        arg: "--compress-zip-here",
        placeholder: "%V",
    },
    Verb {
        key: r"Directory\Background\shell\BoltArcCompress",
        label: "Compress this folder with BoltArc…",
        arg: "--compress",
        placeholder: "%V",
    },
    Verb {
        key: r"SystemFileAssociations\.zip\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tar\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tgz\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.gz\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.zst\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.zip\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tar\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tgz\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.gz\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.zst\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.zip\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tar\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.tgz\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.gz\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.zst\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.7z\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.7z\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.7z\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.rar\shell\BoltArcExtract",
        label: "⚡ Extract with BoltArc",
        arg: "--extract",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.rar\shell\BoltArcExtractHere",
        label: "⚡ Extract Here",
        arg: "--extract-here",
        placeholder: "%1",
    },
    Verb {
        key: r"SystemFileAssociations\.rar\shell\BoltArcExtractToFolder",
        label: "⚡ Extract to new folder",
        arg: "--extract-to-folder",
        placeholder: "%1",
    },
];

/// A single registry value to write. `name: None` = the key's default value.
#[derive(Debug, PartialEq, Eq)]
pub struct RegValue {
    pub key: String,
    pub name: Option<&'static str>,
    pub value: String,
}

/// All registry values for the menu, pointing at `exe`.
/// Pure function — unit-tested on every platform.
pub fn reg_values(exe: &str) -> Vec<RegValue> {
    let mut out = Vec::new();
    for verb in VERBS {
        let base = format!(r"HKCU\Software\Classes\{}", verb.key);
        out.push(RegValue {
            key: base.clone(),
            name: None,
            value: verb.label.to_string(),
        });
        out.push(RegValue {
            key: base.clone(),
            name: Some("Icon"),
            value: format!("\"{exe}\",0"),
        });
        out.push(RegValue {
            key: format!(r"{base}\command"),
            name: None,
            value: format!("\"{exe}\" {} \"{}\"", verb.arg, verb.placeholder),
        });
    }
    out
}

/// Archive extensions BoltArc associates with (double-click → Browse).
/// `.tar.gz` / `.tar.zst` are covered by their final extension.
pub const ARCHIVE_EXTENSIONS: &[&str] = &[".zip", ".tar", ".tgz", ".gz", ".zst", ".7z", ".rar"];

pub const PROG_ID: &str = "BoltArc.Archive";

/// File-association registry values: a ProgID with icon + open command,
/// per-extension default + OpenWithProgids so BoltArc shows in
/// "Open with" / Default Apps. Note: a Windows UserChoice (set when the
/// user explicitly picks a default app) still wins over the Classes
/// default — that is Windows protecting the user's choice.
pub fn association_values(exe: &str) -> Vec<RegValue> {
    let prog = format!(r"HKCU\Software\Classes\{PROG_ID}");
    let mut out = vec![
        RegValue {
            key: prog.clone(),
            name: None,
            value: "BoltArc Archive".to_string(),
        },
        RegValue {
            key: format!(r"{prog}\DefaultIcon"),
            name: None,
            value: format!("\"{exe}\",0"),
        },
        RegValue {
            key: format!(r"{prog}\shell\open\command"),
            name: None,
            value: format!("\"{exe}\" --browse \"%1\""),
        },
    ];
    for ext in ARCHIVE_EXTENSIONS {
        out.push(RegValue {
            key: format!(r"HKCU\Software\Classes\{ext}"),
            name: None,
            value: PROG_ID.to_string(),
        });
        out.push(RegValue {
            key: format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
            name: Some(PROG_ID),
            value: String::new(),
        });
    }
    out
}

/// Verb key paths (for removal / status checks).
pub fn verb_keys() -> Vec<String> {
    VERBS
        .iter()
        .map(|v| format!(r"HKCU\Software\Classes\{}", v.key))
        .collect()
}

#[derive(Debug, Serialize)]
pub struct ContextMenuStatus {
    pub supported: bool,
    pub enabled: bool,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        association_values, reg_values, verb_keys, ContextMenuStatus, ARCHIVE_EXTENSIONS, PROG_ID,
    };
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    /// CREATE_NO_WINDOW — never flash a console from the GUI app.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg(args: &[&str]) -> Result<bool, String> {
        let status = Command::new("reg")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("could not run reg.exe: {e}"))?;
        Ok(status.success())
    }

    pub fn status() -> ContextMenuStatus {
        // Enabled = the folder verb exists (installers write all or none).
        let key = &verb_keys()[1];
        let enabled = reg(&["query", key]).unwrap_or(false);
        ContextMenuStatus {
            supported: true,
            enabled,
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<ContextMenuStatus, String> {
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .to_string();
            for v in reg_values(&exe).into_iter().chain(association_values(&exe)) {
                let mut args: Vec<&str> = vec!["add", &v.key];
                match v.name {
                    Some(name) => args.extend(["/v", name]),
                    None => args.push("/ve"),
                }
                args.extend(["/t", "REG_SZ", "/d", &v.value, "/f"]);
                if !reg(&args)? {
                    return Err(format!("failed to write {}", v.key));
                }
            }
        } else {
            for key in verb_keys() {
                // Ignore "key not found" — removal is idempotent.
                let _ = reg(&["delete", &key, "/f"]);
            }
            let _ = reg(&["delete", &format!(r"HKCU\Software\Classes\{PROG_ID}"), "/f"]);
            for ext in ARCHIVE_EXTENSIONS {
                let _ = reg(&[
                    "delete",
                    &format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
                    "/v",
                    PROG_ID,
                    "/f",
                ]);
                // Remove our default only (the value, not the whole key).
                let _ = reg(&[
                    "delete",
                    &format!(r"HKCU\Software\Classes\{ext}"),
                    "/ve",
                    "/f",
                ]);
            }
        }
        Ok(status())
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::ContextMenuStatus;

    pub fn status() -> ContextMenuStatus {
        ContextMenuStatus {
            supported: false,
            enabled: false,
        }
    }

    pub fn set_enabled(_enabled: bool) -> Result<ContextMenuStatus, String> {
        Err("Explorer context menu is a Windows feature".into())
    }
}

pub fn status() -> ContextMenuStatus {
    imp::status()
}

pub fn set_enabled(enabled: bool) -> Result<ContextMenuStatus, String> {
    imp::set_enabled(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_verb_on_files_folders_and_background() {
        let values = reg_values(r"C:\Apps\BoltArc\BoltArc.exe");
        let commands: Vec<&str> = values
            .iter()
            .filter(|v| v.key.ends_with(r"\command"))
            .map(|v| v.value.as_str())
            .collect();
        assert!(commands.contains(&r#""C:\Apps\BoltArc\BoltArc.exe" --compress "%1""#));
        assert!(commands.contains(&r#""C:\Apps\BoltArc\BoltArc.exe" --compress "%V""#));
        assert!(commands.contains(&r#""C:\Apps\BoltArc\BoltArc.exe" --extract "%1""#));
    }

    #[test]
    fn every_verb_has_label_icon_and_command() {
        let values = reg_values(r"C:\BoltArc.exe");
        assert_eq!(values.len(), VERBS.len() * 3);
        for verb in VERBS {
            let base = format!(r"HKCU\Software\Classes\{}", verb.key);
            assert!(values
                .iter()
                .any(|v| v.key == base && v.name.is_none() && v.value == verb.label));
            assert!(values
                .iter()
                .any(|v| v.key == base && v.name == Some("Icon")));
            assert!(values.iter().any(|v| v.key == format!(r"{base}\command")));
        }
    }

    #[test]
    fn archive_extensions_covered() {
        let keys = verb_keys();
        for ext in [".zip", ".tar", ".tgz", ".gz", ".zst", ".7z", ".rar"] {
            assert!(
                keys.iter().any(|k| k.contains(ext)),
                "missing verb for {ext}"
            );
        }
    }

    #[test]
    fn associations_cover_extensions_with_browse_command() {
        let values = association_values(r"C:\BoltArc.exe");
        for ext in ARCHIVE_EXTENSIONS {
            assert!(values.iter().any(|v| {
                v.key == format!(r"HKCU\Software\Classes\{ext}") && v.value == PROG_ID
            }));
        }
        assert!(values
            .iter()
            .any(|v| v.value == r#""C:\BoltArc.exe" --browse "%1""#));
        assert!(values.iter().any(|v| v.key.ends_with("DefaultIcon")));
    }

    #[test]
    fn instant_compress_verbs_exist() {
        let values = reg_values(r"C:\BoltArc.exe");
        for arg in ["--compress-zip-here", "--compress-zst-here"] {
            // Files, folders (and folder background for ZIP).
            let count = values.iter().filter(|v| v.value.contains(arg)).count();
            assert!(count >= 2, "{arg} count {count}");
        }
        assert!(values.iter().any(|v| v.value == "⚡ Compress to ZIP here"));
        assert!(values.iter().any(|v| v.value == "Compress with BoltArc…"));
    }

    #[test]
    fn extract_here_verbs_exist() {
        let values = reg_values(r"C:\BoltArc.exe");
        assert!(values.iter().any(|v| v.value.contains("--extract-here")));
        assert!(values
            .iter()
            .any(|v| v.value.contains("--extract-to-folder")));
    }

    #[test]
    fn exe_path_with_spaces_is_quoted() {
        let values = reg_values(r"C:\Program Files\BoltArc\BoltArc.exe");
        assert!(values
            .iter()
            .filter(|v| v.key.ends_with(r"\command"))
            .all(|v| v
                .value
                .starts_with(r#""C:\Program Files\BoltArc\BoltArc.exe" --"#)));
    }
    #[test]
    fn no_duplicate_verb_keys_or_labels_per_class() {
        // No duplicates within the same menu: verb keys unique, and
        // for any one registry class (e.g. *, Directory, .zip) each
        // label appears at most once.
        let mut keys = std::collections::HashSet::new();
        for verb in VERBS {
            assert!(keys.insert(verb.key), "duplicate verb key {}", verb.key);
        }
        let mut seen = std::collections::HashSet::new();
        for verb in VERBS {
            let class = verb.key.split(r"\shell\").next().unwrap();
            assert!(
                seen.insert((class, verb.label)),
                "duplicate label {:?} for class {class}",
                verb.label
            );
        }
    }
}
