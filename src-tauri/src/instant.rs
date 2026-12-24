//! One-click "Compress to ZIP here" naming: where the archive lands and
//! what it is called, WinRAR "Add to archive" style — same folder as the
//! selection, named after it, never silently overwriting.

use std::path::{Path, PathBuf};

/// Archive base name (no extension) for a selection:
/// - one item: its file stem (`photos` folder -> `photos`,
///   `report.pdf` -> `report`, `backup.tar.gz` -> `backup.tar`)
/// - many items in one folder: that folder's name
/// - anything else (mixed folders, drive root): `Archive`
pub fn archive_stem(paths: &[PathBuf]) -> String {
    match paths {
        [] => "Archive".to_string(),
        [single] => single
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Archive".to_string()),
        many => {
            let parent = many[0].parent();
            let same_parent = parent.is_some() && many.iter().all(|p| p.parent() == parent);
            if same_parent {
                if let Some(name) = parent.and_then(|p| p.file_name()) {
                    let name = name.to_string_lossy().to_string();
                    if !name.is_empty() {
                        return name;
                    }
                }
            }
            "Archive".to_string()
        }
    }
}

/// Full output path for an instant archive: next to the selection,
/// `stem.ext`, auto-numbered `stem (2).ext`, `stem (3).ext`, … when a
/// file already exists. `exists` is injected for testing.
pub fn output_path(paths: &[PathBuf], extension: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let dir = paths
        .first()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = archive_stem(paths);
    let first = dir.join(format!("{stem}.{extension}"));
    if !exists(&first) {
        return first;
    }
    for n in 2.. {
        let candidate = dir.join(format!("{stem} ({n}).{extension}"));
        if !exists(&candidate) {
            return candidate;
        }
    }
    unreachable!("numbering always finds a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn single_folder_and_file_stems() {
        assert_eq!(archive_stem(&paths(&["/data/photos"])), "photos");
        assert_eq!(archive_stem(&paths(&["/data/report.pdf"])), "report");
        assert_eq!(archive_stem(&paths(&["/data/backup.tar.gz"])), "backup.tar");
        assert_eq!(archive_stem(&paths(&["/data/বাংলা ফোল্ডার"])), "বাংলা ফোল্ডার");
        assert_eq!(archive_stem(&paths(&["/"])), "Archive");
        assert_eq!(archive_stem(&[]), "Archive");
    }

    #[test]
    fn multi_select_uses_parent_folder_name() {
        assert_eq!(
            archive_stem(&paths(&[
                "/data/video files/a.mp4",
                "/data/video files/b.mp4"
            ])),
            "video files"
        );
        // Mixed folders / drive root fall back to "Archive".
        assert_eq!(
            archive_stem(&paths(&["/data/a.txt", "/other/b.txt"])),
            "Archive"
        );
        assert_eq!(archive_stem(&paths(&["/a.txt", "/b.txt"])), "Archive");
    }

    #[test]
    fn output_lands_next_to_selection() {
        let out = output_path(&paths(&["/data/photos"]), "zip", |_| false);
        assert_eq!(out, PathBuf::from("/data/photos.zip"));
        let out = output_path(
            &paths(&["/data/video files/a.mp4", "/data/video files/b.mp4"]),
            "tar.zst",
            |_| false,
        );
        assert_eq!(out, PathBuf::from("/data/video files/video files.tar.zst"));
    }

    #[test]
    fn collision_auto_numbers_never_overwrites() {
        let taken = ["/data/photos.zip", "/data/photos (2).zip"];
        let out = output_path(&paths(&["/data/photos"]), "zip", |p| {
            taken.iter().any(|t| Path::new(t) == p)
        });
        assert_eq!(out, PathBuf::from("/data/photos (3).zip"));
    }
}
