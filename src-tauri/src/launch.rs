//! Command-line launch intent: how BoltArc was opened.
//!
//! Windows Explorer context-menu entries (see `context_menu`) start the app
//! as `BoltArc.exe --compress "%1"` / `--extract "%1"`. A bare path also
//! works (e.g. "Open with BoltArc" or dragging a file onto the exe):
//! archives open in Extract, everything else in Compress.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LaunchIntent {
    /// "compress" | "extract" | "browse" | "extract-here" | "extract-to-folder"
    pub action: String,
    pub paths: Vec<String>,
}

fn is_archive_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    [
        ".zip", ".tar", ".tar.gz", ".tgz", ".tar.zst", ".tzst", ".zst",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Parse argv (without the program name) into an intent, if any.
/// Unknown flags are ignored; a flag with no path yields no intent.
pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Option<LaunchIntent> {
    let mut action: Option<&'static str> = None;
    let mut paths: Vec<String> = Vec::new();

    for arg in args {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        match flag.as_str() {
            "--compress" => action = Some("compress"),
            "--extract" => action = Some("extract"),
            "--browse" | "--open" => action = Some("browse"),
            "--extract-here" => action = Some("extract-here"),
            "--extract-to-folder" => action = Some("extract-to-folder"),
            _ if flag.starts_with('-') => continue, // unknown flag: ignore
            _ => {
                paths.push(arg);
                continue;
            }
        }
        if let Some(value) = inline {
            if !value.is_empty() {
                paths.push(value);
            }
        }
    }

    if paths.is_empty() {
        return None;
    }
    let action = action.unwrap_or_else(|| {
        if paths.len() == 1 && is_archive_path(&paths[0]) {
            // Double-clicking an archive (file association) opens Browse,
            // like WinRAR — look first, extract when ready.
            "browse"
        } else {
            "compress"
        }
    });
    Some(LaunchIntent {
        action: action.to_string(),
        paths,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<LaunchIntent> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_args_no_intent() {
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn compress_folder_with_spaces_and_bengali() {
        let intent = parse(&["--compress", r"C:\Users\Shohrab\আমার ফোল্ডার"]).unwrap();
        assert_eq!(intent.action, "compress");
        assert_eq!(intent.paths, vec![r"C:\Users\Shohrab\আমার ফোল্ডার"]);
    }

    #[test]
    fn compress_multiple_paths() {
        let intent = parse(&["--compress", r"D:\a b.txt", r"D:\c.txt"]).unwrap();
        assert_eq!(intent.paths.len(), 2);
    }

    #[test]
    fn extract_archive() {
        let intent = parse(&["--extract", r"D:\backup.tar.zst"]).unwrap();
        assert_eq!(intent.action, "extract");
        assert_eq!(intent.paths, vec![r"D:\backup.tar.zst"]);
    }

    #[test]
    fn inline_flag_value() {
        let intent = parse(&[r"--extract=D:\x.zip"]).unwrap();
        assert_eq!(intent.action, "extract");
        assert_eq!(intent.paths, vec![r"D:\x.zip"]);
    }

    #[test]
    fn bare_archive_opens_browse() {
        for p in [r"D:\x.ZIP", r"D:\x.tar.gz", r"D:\x.tgz", r"D:\x.tar.zst"] {
            assert_eq!(parse(&[p]).unwrap().action, "browse", "{p}");
        }
    }

    #[test]
    fn extract_here_and_to_folder() {
        assert_eq!(
            parse(&["--extract-here", r"D:\x.zip"]).unwrap().action,
            "extract-here"
        );
        assert_eq!(
            parse(&["--extract-to-folder", r"D:\x.zip"]).unwrap().action,
            "extract-to-folder"
        );
    }

    #[test]
    fn bare_folder_or_file_opens_compress() {
        assert_eq!(parse(&[r"D:\photos"]).unwrap().action, "compress");
        assert_eq!(parse(&[r"D:\notes.txt"]).unwrap().action, "compress");
    }

    #[test]
    fn flag_without_path_is_no_intent() {
        assert_eq!(parse(&["--compress"]), None);
        assert_eq!(parse(&["--unknown-flag"]), None);
    }
}
