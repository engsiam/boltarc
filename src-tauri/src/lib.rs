//! BoltArc desktop shell: thin Tauri commands over `boltarc-core`.
//! All archive logic (and all safety checks) live in the core crate,
//! shared with the `boltarc` CLI.

use boltarc_core::{
    analyze_selection, compress, detect_format, extract, human_bytes, list_with_password,
    read_entry, search_archives, sha256_entry, sha256_file, test_with_password, ArchiveInfo,
    CancelToken, CompressOptions, ExtractOptions, Format, Level, OpReport, Progress, SearchResult,
    SelectionAnalysis, TestReport,
};
mod context_menu;
mod instant;
mod launch;
mod win11_menu;

use launch::LaunchIntent;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
struct AppState {
    current_cancel: Mutex<Option<CancelToken>>,
    initial_intent: Mutex<Option<LaunchIntent>>,
    /// Intents forwarded by later instances (Explorer multi-select spawns
    /// one process per file), buffered briefly so they merge into one.
    pending_intents: Mutex<Vec<LaunchIntent>>,
    flush_scheduled: std::sync::atomic::AtomicBool,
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
    password: Option<String>,
    split_mb: Option<u64>,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    let input_paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    let options = CompressOptions {
        format: parse_format(&format)?,
        level: parse_level(&level),
        overwrite,
        password: password.filter(|p| !p.is_empty()),
        split_bytes: split_mb.filter(|mb| *mb > 0).map(|mb| mb * 1024 * 1024),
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

/// One-click "Compress to ZIP/TAR.ZST here": archive created next to the
/// selection with an auto-numbered name, no options, never overwriting.
#[tauri::command]
async fn compress_here(
    app: AppHandle,
    state: State<'_, AppState>,
    inputs: Vec<String>,
    format: String,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    let input_paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    if input_paths.is_empty() {
        return Err("Nothing selected to compress.".into());
    }
    let fmt = parse_format(&format)?;
    let extension = match fmt {
        Format::Zip => "zip",
        Format::TarZst => "tar.zst",
        _ => return Err("Instant compress supports ZIP and TAR.ZST.".into()),
    };
    let output = instant::output_path(&input_paths, extension, |p| p.exists());
    let options = CompressOptions {
        format: fmt,
        level: Level::Balanced,
        overwrite: false,
        password: None,
        split_bytes: None,
    };
    tauri::async_runtime::spawn_blocking(move || {
        compress(&input_paths, &output, &options, Some(&emitter), &token).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_archive(path: String, password: Option<String>) -> Result<ArchiveInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        list_with_password(&PathBuf::from(path), password.as_deref()).map_err(|e| e.to_string())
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
    password: Option<String>,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    tauri::async_runtime::spawn_blocking(move || {
        extract(
            &PathBuf::from(archive),
            &PathBuf::from(dest),
            &ExtractOptions {
                overwrite,
                password: password.filter(|p| !p.is_empty()),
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
async fn test_archive(path: String, password: Option<String>) -> Result<TestReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        test_with_password(&PathBuf::from(path), password.as_deref()).map_err(|e| e.to_string())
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

/// Extract only the selected entries (Browse view checkboxes).
#[tauri::command]
async fn extract_selected(
    app: AppHandle,
    state: State<'_, AppState>,
    archive: String,
    dest: String,
    entries: Vec<String>,
    overwrite: bool,
    password: Option<String>,
) -> Result<OpReport, String> {
    let token = begin_job(&state);
    let emitter = progress_emitter(app);
    tauri::async_runtime::spawn_blocking(move || {
        extract(
            &PathBuf::from(archive),
            &PathBuf::from(dest),
            &ExtractOptions {
                overwrite,
                only: Some(entries),
                password: password.filter(|p| !p.is_empty()),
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

#[derive(Debug, Serialize)]
struct EntryPreview {
    /// Base64 of the (possibly truncated) entry bytes.
    base64: String,
    truncated: bool,
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Preview one entry without extracting (images / text / PDF in the UI).
#[tauri::command]
async fn preview_entry(
    archive: String,
    entry: String,
    max_bytes: u64,
    password: Option<String>,
) -> Result<EntryPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (bytes, truncated) = read_entry(
            &PathBuf::from(archive),
            &entry,
            max_bytes,
            password.as_deref(),
        )
        .map_err(|e| e.to_string())?;
        Ok(EntryPreview {
            base64: base64_encode(&bytes),
            truncated,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn entry_sha256(
    archive: String,
    entry: String,
    password: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        sha256_entry(&PathBuf::from(archive), &entry, password.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Extract one entry into a temp folder and return its path
/// (used by drag-out to Explorer and "open preview externally").
#[tauri::command]
async fn prepare_entry_file(
    archive: String,
    entry: String,
    password: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = std::env::temp_dir().join("boltarc-drag");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        extract(
            &PathBuf::from(&archive),
            &dir,
            &ExtractOptions {
                overwrite: true,
                only: Some(vec![entry.clone()]),
                password: password.filter(|p| !p.is_empty()),
                ..Default::default()
            },
            None,
            &CancelToken::new(),
        )
        .map_err(|e| e.to_string())?;
        Ok(dir.join(&entry).to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn search_archives_cmd(folder: String, query: String) -> Result<SearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        search_archives(&PathBuf::from(folder), &query).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn analyze_selection_cmd(paths: Vec<String>) -> Result<SelectionAnalysis, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        analyze_selection(&paths).map_err(|e| e.to_string())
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

#[tauri::command]
async fn win11_menu_status() -> win11_menu::Win11MenuStatus {
    tauri::async_runtime::spawn_blocking(win11_menu::status)
        .await
        .unwrap_or(win11_menu::Win11MenuStatus {
            supported: false,
            win11_enabled: false,
            payload_present: false,
            classic_menu: false,
        })
}

#[tauri::command]
async fn set_win11_menu(enabled: bool) -> Result<win11_menu::Win11MenuStatus, String> {
    tauri::async_runtime::spawn_blocking(move || win11_menu::set_win11(enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_classic_menu(enabled: bool) -> Result<win11_menu::Win11MenuStatus, String> {
    tauri::async_runtime::spawn_blocking(move || win11_menu::set_classic(enabled))
        .await
        .map_err(|e| e.to_string())?
}

/// Buffer a forwarded intent and flush the merged result after a short
/// quiet window, so selecting 20 files in Explorer opens ONE BoltArc
/// window with all 20 listed — not 20 windows.
fn queue_intent(app: &AppHandle, intent: LaunchIntent) {
    let state = app.state::<AppState>();
    state.pending_intents.lock().unwrap().push(intent);
    if state
        .flush_scheduled
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return; // a flush is already counting down
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let state = app.state::<AppState>();
        let pending: Vec<LaunchIntent> =
            std::mem::take(&mut *state.pending_intents.lock().unwrap());
        if let Some(merged) = launch::merge_intents(pending) {
            let _ = app.emit("boltarc://intent", merged);
        }
        // Anything that arrived while we flushed gets another round.
        if state.pending_intents.lock().unwrap().is_empty() {
            state
                .flush_scheduled
                .store(false, std::sync::atomic::Ordering::SeqCst);
            // Re-check after clearing the flag to avoid a lost wakeup.
            if state.pending_intents.lock().unwrap().is_empty() {
                break;
            }
            if state
                .flush_scheduled
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                break;
            }
        }
    });
}

pub fn run() {
    let intent = launch::parse_args(std::env::args().skip(1));
    tauri::Builder::default()
        // Single instance FIRST: later launches forward their argv here
        // and exit, instead of opening another window per file.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            if let Some(intent) = launch::parse_args(args.into_iter().skip(1)) {
                queue_intent(app, intent);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .manage(AppState {
            current_cancel: Mutex::new(None),
            initial_intent: Mutex::new(intent),
            pending_intents: Mutex::new(Vec::new()),
            flush_scheduled: std::sync::atomic::AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            compress_files,
            compress_here,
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
            extract_selected,
            preview_entry,
            entry_sha256,
            prepare_entry_file,
            search_archives_cmd,
            analyze_selection_cmd,
            take_initial_intent,
            context_menu_status,
            set_context_menu,
            win11_menu_status,
            set_win11_menu,
            set_classic_menu
        ])
        .run(tauri::generate_context!())
        .expect("error while running BoltArc");
}
