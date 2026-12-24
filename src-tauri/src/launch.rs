//! Command-line launch intent: how BoltArc was opened.
//!
//! Windows Explorer context-menu entries (see `context_menu`) start the app
//! as `BoltArc.exe --compress "%1"` / `--extract "%1"`. A bare path also
//! works (e.g. "Open with BoltArc" or dragging a file onto the exe):
//! archives open in Extract, everything else in Compress.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LaunchIntent {
    /// "compress" | "compress-zip-here" | "compress-zst-here" | "extract"
    /// | "browse" | "extract-here" | "extract-to-folder"
    pub action: String,
    pub paths: Vec<String>,
}

/// Instant one-click verbs: run headless — the main window must NOT
/// appear; only a small progress window (and a toast when done).
pub fn is_instant_action(action: &str) -> bool {
    matches!(
        action,
        "compress-zip-here" | "compress-zst-here" | "extract-here" | "extract-to-folder"
    )
}

/// How a launch should present itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    /// Normal launch / options intent: show the main window.
    Main,
    /// Instant right-click verb: main window stays hidden.
    Instant,
}

pub fn launch_mode(intent: Option<&LaunchIntent>) -> LaunchMode {
    match intent {
        Some(intent) if is_instant_action(&intent.action) => LaunchMode::Instant,
        _ => LaunchMode::Main,
    }
}

impl LaunchIntent {
    pub fn is_instant(&self) -> bool {
        is_instant_action(&self.action)
    }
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
            "--compress-zip-here" => action = Some("compress-zip-here"),
            "--compress-zst-here" => action = Some("compress-zst-here"),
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

/// Merge intents that arrived together (Explorer multi-select spawns one
/// process per file; single-instance forwards each argv to the running
/// app). Same-action paths combine into one intent, de-duplicated.
/// Mixed actions: instant one-click compress wins (it must produce ONE
/// archive), then compress (collect every path), extract-here,
/// extract-to-folder, and finally the first browse/extract.
pub fn merge_intents(intents: Vec<LaunchIntent>) -> Option<LaunchIntent> {
    if intents.is_empty() {
        return None;
    }
    if intents.len() == 1 {
        return intents.into_iter().next();
    }
    for action in [
        "compress-zip-here",
        "compress-zst-here",
        "compress",
        "extract-here",
        "extract-to-folder",
    ] {
        let mut paths: Vec<String> = Vec::new();
        for intent in &intents {
            if intent.action == action {
                for path in &intent.paths {
                    if !paths.contains(path) {
                        paths.push(path.clone());
                    }
                }
            }
        }
        if !paths.is_empty() {
            // For compress, also collect paths from any other intent:
            // the user selected them all together.
            if action == "compress" {
                for intent in &intents {
                    for path in &intent.paths {
                        if !paths.contains(path) {
                            paths.push(path.clone());
                        }
                    }
                }
            }
            return Some(LaunchIntent {
                action: action.to_string(),
                paths,
            });
        }
    }
    intents.into_iter().next()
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
    fn merge_multi_select_compress() {
        // Explorer with 3 files selected -> 3 forwarded --compress intents.
        let merged = merge_intents(vec![
            parse(&["--compress", r"D:\a.txt"]).unwrap(),
            parse(&["--compress", r"D:\b c.txt"]).unwrap(),
            parse(&["--compress", r"D:\বাংলা.txt"]).unwrap(),
            parse(&["--compress", r"D:\a.txt"]).unwrap(), // duplicate
        ])
        .unwrap();
        assert_eq!(merged.action, "compress");
        assert_eq!(merged.paths.len(), 3);
        assert_eq!(merged.paths[1], r"D:\b c.txt");
    }

    #[test]
    fn merge_extract_here_multiple_archives() {
        let merged = merge_intents(vec![
            parse(&["--extract-here", r"D:\a.zip"]).unwrap(),
            parse(&["--extract-here", r"D:\b.zip"]).unwrap(),
        ])
        .unwrap();
        assert_eq!(merged.action, "extract-here");
        assert_eq!(merged.paths.len(), 2);
    }

    #[test]
    fn merge_mixed_prefers_compress_and_collects_all() {
        let merged = merge_intents(vec![
            parse(&["--extract", r"D:\a.zip"]).unwrap(),
            parse(&["--compress", r"D:\b.txt"]).unwrap(),
        ])
        .unwrap();
        assert_eq!(merged.action, "compress");
        assert_eq!(merged.paths.len(), 2);
    }

    #[test]
    fn merge_single_and_empty() {
        assert_eq!(merge_intents(vec![]), None);
        let one = parse(&["--browse", r"D:\a.zip"]).unwrap();
        assert_eq!(merge_intents(vec![one.clone()]), Some(one));
    }

    #[test]
    fn instant_compress_args() {
        assert_eq!(
            parse(&["--compress-zip-here", r"D:\photos"])
                .unwrap()
                .action,
            "compress-zip-here"
        );
        assert_eq!(
            parse(&["--compress-zst-here", r"D:\a.txt", r"D:\b.txt"])
                .unwrap()
                .paths
                .len(),
            2
        );
    }

    #[test]
    fn merge_instant_multi_select_one_archive() {
        // Classic menu multi-select: one process per file, forwarded here.
        let merged = merge_intents(vec![
            parse(&["--compress-zip-here", r"D:\a.txt"]).unwrap(),
            parse(&["--compress-zip-here", r"D:\b.txt"]).unwrap(),
            parse(&["--compress-zip-here", r"D:\a.txt"]).unwrap(),
        ])
        .unwrap();
        assert_eq!(merged.action, "compress-zip-here");
        assert_eq!(merged.paths.len(), 2);
    }

    #[test]
    fn instant_verbs_route_headless() {
        for flag in [
            "--compress-zip-here",
            "--compress-zst-here",
            "--extract-here",
            "--extract-to-folder",
        ] {
            let intent = parse(&[flag, r"D:\x.zip"]).unwrap();
            assert!(intent.is_instant(), "{flag}");
            assert_eq!(launch_mode(Some(&intent)), LaunchMode::Instant, "{flag}");
        }
    }

    #[test]
    fn options_and_normal_launches_show_main() {
        for args in [
            vec!["--compress", r"D:\photos"],
            vec!["--browse", r"D:\x.zip"],
            vec!["--extract", r"D:\x.zip"],
            vec![r"D:\x.zip"],  // double-click archive
            vec![r"D:\photos"], // bare folder
        ] {
            let intent = parse(&args).unwrap();
            assert!(!intent.is_instant(), "{args:?}");
            assert_eq!(launch_mode(Some(&intent)), LaunchMode::Main, "{args:?}");
        }
        // Plain double-click of the app icon: no intent, main window.
        assert_eq!(launch_mode(None), LaunchMode::Main);
    }

    #[test]
    fn flag_without_path_is_no_intent() {
        assert_eq!(parse(&["--compress"]), None);
        assert_eq!(parse(&["--unknown-flag"]), None);
    }
}
