//! BoltArc desktop shell: thin Tauri commands over `boltarc-core`.
//! All archive logic (and all safety checks) live in the core crate,
//! shared with the `boltarc` CLI.

use boltarc_core::{
    compress, detect_format, extract, human_bytes, list, sha256_file, test, ArchiveInfo,
    CancelToken, CompressOptions, ExtractOptions, Format, Level, OpReport, Progress, TestReport,
};
mod context_menu;
mod launch;

use launch::LaunchIntent;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
struct AppState {
    current_cancel: Mutex<Option<CancelToken>>,
    initial_intent: Mutex<Option<LaunchIntent>>,
}

#[derive(Debug, Serialize)]
struct PathInfo {
    path: String,
    name: String,
    is_dir: bool,
    size: u64,
    size_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryEntry {
    kind: String,
    title: String,
    detail: String,
    path: String,
    timestamp_ms: u64,
}

fn parse_format(s: &str) -> Result<Format, String> {
    match s {
        "zip" => Ok(Format::Zip),
        "tar.zst" => Ok(Format::TarZst),
        "tar.gz" => Ok(Format::TarGz),
        "tar" => Ok(Format::Tar),
        other => Err(format!("unknown format: {other}")),
    }
}

fn parse_level(s: &str) -> Level {
    match s {
        "fast" => Level::Fast,
        "max" => Level::Max,
        _ => Level::Balanced,
    }
}

/// Throttled progress bridge: core callbacks -> `boltarc://progress` events.
fn progress_emitter(app: AppHandle) -> impl Fn(&Progress) + Send + Sync {
    let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
    move |p: &Progress| {
        let mut last = last.lock().unwrap();
        if last.elapsed().as_millis() < 60 && p.bytes_done < p.bytes_total {
            return;
        }
        *last = std::time::Instant::now();
        let _ = app.emit("boltarc://progress", p.clone());
    }
}

fn begin_job(state: &State<AppState>) -> CancelToken {
    let token = CancelToken::new();
    *state.current_cancel.lock().unwrap() = Some(token.clone());
    token
}

#[tauri::command]
fn cancel_current(state: State<AppState>) {
    if let Some(token) = state.current_cancel.lock().unwrap().as_ref() {
        token.cancel();
    }
}

#[tauri::command]
fn path_info(paths: Vec<String>) -> Vec<PathInfo> {
    paths
        .iter()
        .map(|p| {
            let path = PathBuf::from(p);
            let meta = std::fs::metadata(&path).ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = if is_dir {
                dir_size(&path)
            } else {
                meta.map(|m| m.len()).unwrap_or(0)
            };
            PathInfo {
                name: path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone()),
                path: p.clone(),
                is_dir,
                size,
                size_label: human_bytes(size),
            }
        })
        .collect()
}

fn dir_size(path: &PathBuf) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else if let Ok(m) = entry.metadata() {
                total += m.len();
            }
        }
    }
    total
}

#[tauri::command]
async fn compress_files(
    app: AppHandle,
    state: State<'_, AppState>,
    inputs: Vec<String>,
    output: String,
    format: String,
    level: String,
    overwrite: bool,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    let input_paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    let options = CompressOptions {
        format: parse_format(&format)?,
        level: parse_level(&level),
        overwrite,
    };
    tauri::async_runtime::spawn_blocking(move || {
        compress(
            &input_paths,
            &PathBuf::from(output),
            &options,
            Some(&emitter),
            &token,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_archive(path: String) -> Result<ArchiveInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        list(&PathBuf::from(path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn extract_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    archive: String,
    dest: String,
    overwrite: bool,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    tauri::async_runtime::spawn_blocking(move || {
        extract(
            &PathBuf::from(archive),
            &PathBuf::from(dest),
            &ExtractOptions {
                overwrite,
                ..Default::default()
            },
            Some(&emitter),
            &token,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn test_archive(path: String) -> Result<TestReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        test(&PathBuf::from(path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn sha256_archive(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        sha256_file(&PathBuf::from(path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn archive_format(path: String) -> Result<String, String> {
    detect_format(&PathBuf::from(path))
        .map(|f| f.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let target = if p.is_dir() {
        p
    } else {
        p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(&target);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&target);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&target);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links can be opened".into());
    }
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&url);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&url);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn history_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("history.json"))
}

#[tauri::command]
fn get_history(app: AppHandle) -> Vec<HistoryEntry> {
    let Ok(path) = history_path(&app) else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn record_history(app: AppHandle, entry: HistoryEntry) -> Result<Vec<HistoryEntry>, String> {
    let path = history_path(&app)?;
    let mut entries = get_history(app);
    entries.insert(0, entry);
    entries.truncate(100);
    let json = serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(entries)
}

#[tauri::command]
fn clear_history(app: AppHandle) -> Result<(), String> {
    let path = history_path(&app)?;
    std::fs::write(path, "[]").map_err(|e| e.to_string())
}

/// How the app was launched (Explorer right-click, bare path, or normal).
/// The frontend calls this once on load; `take` so it applies only once.
#[tauri::command]
fn take_initial_intent(state: State<AppState>) -> Option<LaunchIntent> {
    state.initial_intent.lock().unwrap().take()
}

#[tauri::command]
fn context_menu_status() -> context_menu::ContextMenuStatus {
    context_menu::status()
}

#[tauri::command]
fn set_context_menu(enabled: bool) -> Result<context_menu::ContextMenuStatus, String> {
    context_menu::set_enabled(enabled)
}

pub fn run() {
    let intent = launch::parse_args(std::env::args().skip(1));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            current_cancel: Mutex::new(None),
            initial_intent: Mutex::new(intent),
        })
        .invoke_handler(tauri::generate_handler![
            compress_files,
            list_archive,
            extract_archive,
            test_archive,
            sha256_archive,
            archive_format,
            path_info,
            open_folder,
            open_url,
            cancel_current,
            get_history,
            record_history,
            clear_history,
            take_initial_intent,
            context_menu_status,
            set_context_menu
        ])
        .run(tauri::generate_context!())
        .expect("error while running BoltArc");
}
