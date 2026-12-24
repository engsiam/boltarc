//! BoltArc Windows 11 first-level Explorer context menu.
//!
//! This crate builds `boltarc_shell.dll`, an `IExplorerCommand` COM shell
//! extension. Windows 11 only shows third-party verbs in the FIRST
//! right-click menu when they come from a packaged identity (sparse MSIX,
//! see `shell/AppxManifest.xml` in the repo root) — classic registry verbs
//! land under "Show more options". The DLL itself is tiny: it reads the
//! selected paths from `IShellItemArray` and launches the installed
//! `BoltArc.exe` (sitting next to the DLL) with the same `--compress` /
//! `--extract-here` / … arguments the classic menu uses, passing ALL
//! selected paths in one invocation.
//!
//! The pure logic (verb definitions, archive detection, command-line
//! quoting) lives here and is unit-tested on every platform; the COM
//! plumbing is in `com.rs`, compiled only on Windows.

#[cfg(target_os = "windows")]
mod com;

/// COM class id of the "BoltArc" submenu root for files/folders.
/// Must match `shell/AppxManifest.xml`.
pub const CLSID_COMPRESS: &str = "30c7b395-3df9-4746-ba22-d888c80f4eca";
/// COM class id of the archive submenu root ("BoltArc").
/// Must match `shell/AppxManifest.xml`.
pub const CLSID_ARCHIVE: &str = "3083804c-49d4-4caf-888c-4b9a21db0c07";

/// One menu verb. The two root verbs are COM classes registered in the
/// sparse package manifest; sub-verbs are created by a root's
/// `EnumSubCommands` and need no registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbKind {
    /// "BoltArc" submenu root for files/folders (COM class).
    CompressRoot,
    /// One-click: ZIP created right there, no options window.
    CompressZipHere,
    /// One-click: TAR.ZST created right there, no options window.
    CompressZstHere,
    /// Opens the app Compress view with the selection (options).
    Compress,
    /// "BoltArc" submenu root for archives (COM class).
    ArchiveRoot,
    ExtractHere,
    ExtractToFolder,
    Open,
}

impl VerbKind {
    pub fn title(self) -> &'static str {
        match self {
            VerbKind::CompressRoot => "BoltArc",
            VerbKind::CompressZipHere => "\u{26a1} Compress to ZIP here",
            VerbKind::CompressZstHere => "Compress to TAR.ZST here",
            VerbKind::Compress => "Compress with BoltArc\u{2026}",
            VerbKind::ArchiveRoot => "BoltArc",
            VerbKind::ExtractHere => "Extract Here",
            VerbKind::ExtractToFolder => "Extract to new folder",
            VerbKind::Open => "Open with BoltArc",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            VerbKind::CompressRoot => "BoltArc compress actions",
            VerbKind::CompressZipHere => "Create a ZIP right here, one click, no options",
            VerbKind::CompressZstHere => "Create a TAR.ZST right here (fastest), one click",
            VerbKind::Compress => "Open BoltArc to choose format, level and options",
            VerbKind::ArchiveRoot => "BoltArc archive actions",
            VerbKind::ExtractHere => "Extract this archive here with BoltArc",
            VerbKind::ExtractToFolder => "Extract this archive to a new folder with BoltArc",
            VerbKind::Open => "Browse this archive in BoltArc",
        }
    }

    /// BoltArc.exe argument for this verb (`None` for the submenu root,
    /// which never invokes directly).
    pub fn arg(self) -> Option<&'static str> {
        match self {
            VerbKind::CompressRoot => None,
            VerbKind::CompressZipHere => Some("--compress-zip-here"),
            VerbKind::CompressZstHere => Some("--compress-zst-here"),
            VerbKind::Compress => Some("--compress"),
            VerbKind::ArchiveRoot => None,
            VerbKind::ExtractHere => Some("--extract-here"),
            VerbKind::ExtractToFolder => Some("--extract-to-folder"),
            VerbKind::Open => Some("--browse"),
        }
    }

    /// Stable canonical-name GUID per verb (IExplorerCommand::GetCanonicalName).
    pub fn canonical_guid(self) -> &'static str {
        match self {
            VerbKind::CompressRoot => CLSID_COMPRESS,
            VerbKind::CompressZipHere => "a1f3c2d4-5e6b-4a7c-8d9e-0f1a2b3c4d5e",
            VerbKind::CompressZstHere => "b2e4d3c5-6f7a-4b8d-9e0f-1a2b3c4d5e6f",
            VerbKind::Compress => "c3d5e4f6-7a8b-4c9e-af10-2b3c4d5e6f70",
            VerbKind::ArchiveRoot => CLSID_ARCHIVE,
            VerbKind::ExtractHere => "e4d48a0f-695b-4970-beed-17941d929eea",
            VerbKind::ExtractToFolder => "3660e52b-c766-4a9a-88f3-961860708b84",
            VerbKind::Open => "5b75b22f-eab6-43c6-a645-2e4b0b7d8cdc",
        }
    }

    pub fn subcommands(self) -> &'static [VerbKind] {
        match self {
            VerbKind::CompressRoot => &[
                VerbKind::CompressZipHere,
                VerbKind::CompressZstHere,
                VerbKind::Compress,
            ],
            VerbKind::ArchiveRoot => &[
                VerbKind::ExtractHere,
                VerbKind::ExtractToFolder,
                VerbKind::Open,
            ],
            _ => &[],
        }
    }
}

/// Archive extensions the submenu is registered for. `.tar.gz` and
/// `.tar.zst` match through their final extension (`.gz` / `.zst`),
/// exactly like the classic registry menu.
pub const ARCHIVE_EXTENSIONS: &[&str] = &[".zip", ".tar", ".tgz", ".gz", ".zst", ".7z", ".rar"];

pub fn is_archive_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    ARCHIVE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}

/// The Compress verb hides itself when every selected item is already an
/// archive (those get the BoltArc submenu instead). Mixed selections and
/// unknown/empty selections keep it visible.
pub fn compress_visible(paths: &[String]) -> bool {
    paths.is_empty() || !paths.iter().all(|p| is_archive_path(p))
}

/// Quote one argument for a Windows command line (CommandLineToArgvW rules):
/// wrap in quotes when it contains spaces, quotes or is empty; backslashes
/// before a quote (or at the end, before the closing quote) are doubled.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Full command line launching `exe` for `kind` with every selected path.
/// `None` for the submenu root or an empty selection.
pub fn build_command_line(exe: &str, kind: VerbKind, paths: &[String]) -> Option<String> {
    let arg = kind.arg()?;
    if paths.is_empty() {
        return None;
    }
    let mut cmd = format!("{} {}", quote_arg(exe), arg);
    for path in paths {
        cmd.push(' ');
        cmd.push_str(&quote_arg(path));
    }
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn compress_command_all_selected_paths_one_invocation() {
        let cmd = build_command_line(
            r"C:\Users\Shohrab\AppData\Local\BoltArc\BoltArc.exe",
            VerbKind::CompressZipHere,
            &paths(&[r"D:\a b.txt", r"D:\বাংলা ফোল্ডার", r"D:\c.txt"]),
        )
        .unwrap();
        assert_eq!(
            cmd,
            r#"C:\Users\Shohrab\AppData\Local\BoltArc\BoltArc.exe --compress-zip-here "D:\a b.txt" "D:\বাংলা ফোল্ডার" D:\c.txt"#
        );
    }

    #[test]
    fn exe_path_with_spaces_is_quoted() {
        let cmd = build_command_line(
            r"C:\Program Files\BoltArc\BoltArc.exe",
            VerbKind::ExtractHere,
            &paths(&[r"D:\backup.zip"]),
        )
        .unwrap();
        assert_eq!(
            cmd,
            r#""C:\Program Files\BoltArc\BoltArc.exe" --extract-here D:\backup.zip"#
        );
    }

    #[test]
    fn trailing_backslash_and_embedded_quote_escaping() {
        assert_eq!(quote_arg(r"D:\my folder\"), r#""D:\my folder\\""#);
        assert_eq!(quote_arg(r#"D:\a"b"#), r#""D:\a\"b""#);
        assert_eq!(quote_arg(""), r#""""#);
        assert_eq!(quote_arg(r"D:\plain.txt"), r"D:\plain.txt");
    }

    #[test]
    fn archive_verbs_map_to_existing_app_args() {
        assert_eq!(VerbKind::ExtractHere.arg(), Some("--extract-here"));
        assert_eq!(VerbKind::ExtractToFolder.arg(), Some("--extract-to-folder"));
        assert_eq!(VerbKind::Open.arg(), Some("--browse"));
        assert_eq!(VerbKind::ArchiveRoot.arg(), None);
        assert!(
            build_command_line("BoltArc.exe", VerbKind::ArchiveRoot, &paths(&[r"D:\a.zip"]))
                .is_none()
        );
        assert!(build_command_line("BoltArc.exe", VerbKind::Compress, &[]).is_none());
        assert_eq!(VerbKind::CompressZipHere.arg(), Some("--compress-zip-here"));
        assert_eq!(VerbKind::CompressZstHere.arg(), Some("--compress-zst-here"));
        assert_eq!(VerbKind::CompressRoot.arg(), None);
    }

    #[test]
    fn compress_hidden_only_for_all_archive_selection() {
        assert!(!compress_visible(&paths(&[r"D:\a.zip"])));
        assert!(!compress_visible(&paths(&[r"D:\a.ZIP", r"D:\b.tar.zst"])));
        assert!(compress_visible(&paths(&[r"D:\a.zip", r"D:\b.txt"])));
        assert!(compress_visible(&paths(&[r"D:\photos"])));
        assert!(compress_visible(&[]));
    }

    #[test]
    fn archive_extensions_cover_task_list() {
        for p in [
            r"D:\a.zip",
            r"D:\a.tar",
            r"D:\a.tgz",
            r"D:\a.tar.gz",
            r"D:\a.tar.zst",
            r"D:\a.7z",
            r"D:\a.rar",
        ] {
            assert!(is_archive_path(p), "{p}");
        }
        assert!(!is_archive_path(r"D:\a.mp4"));
    }

    #[test]
    fn submenu_shape() {
        assert_eq!(VerbKind::ArchiveRoot.subcommands().len(), 3);
        assert_eq!(VerbKind::ArchiveRoot.title(), "BoltArc");
        assert_eq!(VerbKind::CompressRoot.title(), "BoltArc");
        assert_eq!(
            VerbKind::CompressRoot.subcommands(),
            &[
                VerbKind::CompressZipHere,
                VerbKind::CompressZstHere,
                VerbKind::Compress
            ]
        );
        assert_eq!(
            VerbKind::CompressZipHere.title(),
            "\u{26a1} Compress to ZIP here"
        );
        assert_eq!(VerbKind::Compress.title(), "Compress with BoltArc\u{2026}");
        // Canonical GUIDs are all distinct.
        let guids: Vec<&str> = [
            VerbKind::CompressRoot,
            VerbKind::CompressZipHere,
            VerbKind::CompressZstHere,
            VerbKind::Compress,
            VerbKind::ArchiveRoot,
            VerbKind::ExtractHere,
            VerbKind::ExtractToFolder,
            VerbKind::Open,
        ]
        .iter()
        .map(|k| k.canonical_guid())
        .collect();
        let mut dedup = guids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(guids.len(), dedup.len());
    }
}
