//! BoltArc desktop shell: thin Tauri commands over `boltarc-core`.
//! All archive logic (and all safety checks) live in the core crate,
//! shared with the `boltarc` CLI.

use boltarc_core::{
    analyze_selection, compress, detect_format, extract, human_bytes, list_with_password,
    read_entry, search_archives, sha256_entry, sha256_file, test_with_password, ArchiveInfo,
    CancelToken, CompressOptions, Error as CoreError, ExtractOptions, Format, Level, OpReport,
    Progress, SearchResult, SelectionAnalysis, TestReport,
};
mod context_menu;
mod instant;
mod launch;
mod win11_menu;

use launch::LaunchIntent;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

#[derive(Default)]
struct AppState {
    current_cancel: Mutex<Option<CancelToken>>,
    initial_intent: Mutex<Option<LaunchIntent>>,
    /// Intents forwarded by later instances (Explorer multi-select spawns
    /// one process per file), buffered briefly so they merge into one.
    pending_intents: Mutex<Vec<LaunchIntent>>,
    flush_scheduled: AtomicBool,
    /// True once the main window has been shown (normal launch, options
    /// intent, or the user opening the app during an instant job).
    /// Instant right-click verbs never set this — the main UI must not
    /// appear for them.
    main_shown: AtomicBool,
    /// Instant jobs running or waiting on their error dialog. When this
    /// reaches zero and the main window was never shown, the process
    /// exits — an instant-only launch leaves nothing behind.
    instant_active: AtomicUsize,
    /// Serializes instant jobs (one progress window, one cancel token).
    instant_lock: Mutex<()>,
    /// Current instant job state, for the progress window to read on
    /// mount (events alone could race its listener registration).
    instant_state: Mutex<Option<InstantState>>,
    /// Reply channel while the progress window shows a password or
    /// overwrite-collision prompt; the job thread blocks on it.
    instant_reply: Mutex<Option<std::sync::mpsc::Sender<(String, String)>>>,
    /// Last instant intent, so the error dialog can offer Retry.
    last_instant: Mutex<Option<LaunchIntent>>,
    /// Bumped per instant job; stale window-show timers from a finished
    /// job check it and never resurrect a closed progress window
    /// (the "stuck at 100%" bug).
    progress_generation: AtomicUsize,
    /// Whether the progress window was actually shown for this job
    /// (slow jobs get a Done state; fast jobs stay toast-only).
    progress_shown: AtomicBool,
}

/// State shown in the small standalone progress window.
#[derive(Debug, Clone, Serialize, Default)]
struct InstantState {
    /// "running" | "done" | "error" | "password" | "collision"
    phase: String,
    title: String,
    detail: String,
    /// Output file/folder path (shown while running and on Done).
    output_path: String,
    /// Final archive size / extracted bytes on Done.
    final_bytes: u64,
    /// Archive size as % of original (compress only).
    ratio_percent: Option<f64>,
    elapsed_ms: u64,
    /// Instant jobs waiting behind this one.
    queued: usize,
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
        "7z" => Ok(Format::SevenZip),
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

/// Pause/resume the running job (instant progress window + main UI).
#[tauri::command]
fn set_paused(state: State<AppState>, paused: bool) {
    if let Some(token) = state.current_cancel.lock().unwrap().as_ref() {
        token.set_paused(paused);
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
        .map_err(|e| friendly_error(&e.to_string()))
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
        .map_err(|e| friendly_error(&e.to_string()))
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

fn push_history(app: &AppHandle, entry: HistoryEntry) -> Result<Vec<HistoryEntry>, String> {
    let path = history_path(app)?;
    let mut entries = get_history(app.clone());
    entries.insert(0, entry);
    entries.truncate(100);
    let json = serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(entries)
}

#[tauri::command]
fn record_history(app: AppHandle, entry: HistoryEntry) -> Result<Vec<HistoryEntry>, String> {
    push_history(&app, entry)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
/// window with all 20 listed — not 20 windows. Instant verbs flush
/// faster (350 ms) so one-click compress feels instant, while still
/// collecting the per-file processes of a classic-menu multi-select.
fn queue_intent(app: &AppHandle, intent: LaunchIntent) {
    let instant = intent.is_instant();
    let state = app.state::<AppState>();
    state.pending_intents.lock().unwrap().push(intent);
    if state.flush_scheduled.swap(true, Ordering::SeqCst) {
        return; // a flush is already counting down
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(if instant {
            350
        } else {
            700
        }));
        let state = app.state::<AppState>();
        let pending: Vec<LaunchIntent> =
            std::mem::take(&mut *state.pending_intents.lock().unwrap());
        if let Some(merged) = launch::merge_intents(pending) {
            if merged.is_instant() {
                // Headless: never emit to (or raise) the main window.
                run_instant(&app, merged);
            } else {
                let _ = app.emit("boltarc://intent", merged);
            }
        }
        // Anything that arrived while we flushed gets another round.
        if state.pending_intents.lock().unwrap().is_empty() {
            state.flush_scheduled.store(false, Ordering::SeqCst);
            // Re-check after clearing the flag to avoid a lost wakeup.
            if state.pending_intents.lock().unwrap().is_empty() {
                break;
            }
            if state.flush_scheduled.swap(true, Ordering::SeqCst) {
                break;
            }
        }
    });
}

/// Show and focus the main window, marking it as shown so an
/// instant-only process no longer exits by itself.
fn show_main(app: &AppHandle) {
    app.state::<AppState>()
        .main_shown
        .store(true, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Exit if this process only ever ran instant jobs (main UI never
/// shown) and none are active anymore.
fn maybe_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.instant_active.load(Ordering::SeqCst) == 0 && !state.main_shown.load(Ordering::SeqCst)
    {
        app.exit(0);
    }
}

fn set_instant_state(app: &AppHandle, phase: &str, title: &str, detail: &str) {
    let app_state = app.state::<AppState>();
    let prev = app_state.instant_state.lock().unwrap().clone();
    let queued = app_state
        .instant_active
        .load(Ordering::SeqCst)
        .saturating_sub(1);
    let state = InstantState {
        phase: phase.to_string(),
        title: title.to_string(),
        detail: detail.to_string(),
        output_path: prev
            .as_ref()
            .map(|p| p.output_path.clone())
            .unwrap_or_default(),
        queued,
        ..Default::default()
    };
    *app_state.instant_state.lock().unwrap() = Some(state.clone());
    let _ = app.emit("boltarc://instant", state);
}

fn set_instant_output(app: &AppHandle, output_path: &str) {
    let app_state = app.state::<AppState>();
    let mut guard = app_state.instant_state.lock().unwrap();
    if let Some(state) = guard.as_mut() {
        state.output_path = output_path.to_string();
        let state = state.clone();
        drop(guard);
        let _ = app.emit("boltarc://instant", state);
    }
}

/// Create the small progress window (hidden) if it does not exist yet.
/// Window creation happens on the main thread.
fn ensure_progress_window(app: &AppHandle) {
    if app.get_webview_window("progress").is_some() {
        return;
    }
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if app2.get_webview_window("progress").is_some() {
            return;
        }
        let _ = WebviewWindowBuilder::new(&app2, "progress", WebviewUrl::App("index.html".into()))
            .title("BoltArc")
            .inner_size(560.0, 368.0)
            .min_inner_size(480.0, 320.0)
            .resizable(false)
            .decorations(false)
            .center()
            .always_on_top(true)
            .visible(false)
            .build();
    });
}

fn show_progress_window(app: &AppHandle) {
    ensure_progress_window(app);
    if let Some(window) = app.get_webview_window("progress") {
        app.state::<AppState>()
            .progress_shown
            .store(true, Ordering::SeqCst);
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn close_progress_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("progress") {
        let _ = window.close();
    }
}

fn toast(app: &AppHandle, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title("BoltArc")
        .body(body)
        .show();
}

/// Plain-language version of common OS errors (locked file, disk
/// full, permission) instead of raw "I/O error: ... (os error N)".
fn friendly_error(msg: &str) -> String {
    let lower = msg.to_lowercase();
    if lower.contains("os error 112") || lower.contains("not enough space") {
        "Not enough disk space to finish. Free some space and try again.".into()
    } else if lower.contains("os error 32")
        || lower.contains("being used by another process")
        || lower.contains("sharing violation")
    {
        "A file is open in another program and locked. Close it and try again.".into()
    } else if lower.contains("os error 5") || lower.contains("permission denied") {
        "Permission denied — BoltArc cannot write there. Try a different folder.".into()
    } else if lower.contains("os error 206") || lower.contains("filename or extension is too long")
    {
        "A path is too long for Windows. Move the files closer to the drive root and try again."
            .into()
    } else {
        msg.to_string()
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

struct InstantOutcome {
    toast_body: String,
    history: HistoryEntry,
    output_path: String,
    final_bytes: u64,
    ratio_percent: Option<f64>,
    elapsed_ms: u64,
}

/// Execute one instant job. Runs on a worker thread; the main window
/// is never touched. Fast jobs (<800 ms) never show the progress
/// window at all — just the toast.
fn run_instant(app: &AppHandle, intent: LaunchIntent) {
    let state = app.state::<AppState>();
    state.instant_active.fetch_add(1, Ordering::SeqCst);
    *state.last_instant.lock().unwrap() = Some(intent.clone());
    let app = app.clone();
    std::thread::spawn(move || {
        // One instant job at a time; later ones queue behind it.
        let state = app.state::<AppState>();
        let _guard = state.instant_lock.lock().unwrap();
        let paths: Vec<PathBuf> = intent.paths.iter().map(PathBuf::from).collect();

        // Title + work plan.
        let (title, plan) = match intent.action.as_str() {
            "compress-zip-here" | "compress-zst-here" => {
                let (format, ext) = if intent.action == "compress-zip-here" {
                    (Format::Zip, "zip")
                } else {
                    (Format::TarZst, "tar.zst")
                };
                let output = instant::output_path(&paths, ext, |p| p.exists());
                let title = file_name(&output);
                (title, InstantPlan::Compress { format, output })
            }
            _ => {
                let title = if paths.len() == 1 {
                    file_name(&paths[0])
                } else {
                    format!("{} archives", paths.len())
                };
                (
                    title,
                    InstantPlan::Extract {
                        to_folder: intent.action == "extract-to-folder",
                    },
                )
            }
        };

        let generation = app
            .state::<AppState>()
            .progress_generation
            .fetch_add(1, Ordering::SeqCst)
            + 1;
        app.state::<AppState>()
            .progress_shown
            .store(false, Ordering::SeqCst);
        set_instant_state(&app, "running", &title, "");
        if let InstantPlan::Compress { output, .. } = &plan {
            set_instant_output(&app, &output.display().to_string());
        }
        ensure_progress_window(&app);

        // Show the progress window only if the job is still running
        // after 800 ms — fast zips are toast-only.
        let done = Arc::new(AtomicBool::new(false));
        {
            let app = app.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(800));
                // Generation guard: a timer from a finished job must
                // never resurrect the window (stuck-at-100% bug).
                let current = app
                    .state::<AppState>()
                    .progress_generation
                    .load(Ordering::SeqCst);
                if !done.load(Ordering::SeqCst) && current == generation {
                    show_progress_window(&app);
                }
            });
        }

        let token = CancelToken::new();
        *app.state::<AppState>().current_cancel.lock().unwrap() = Some(token.clone());
        let emitter = progress_emitter(app.clone());
        let result = execute_instant(&app, &title, &paths, &plan, &emitter, &token);
        done.store(true, Ordering::SeqCst);

        match result {
            Ok(outcome) => {
                let _ = push_history(&app, outcome.history);
                let _ = app.emit("boltarc://history", ());
                let shown = app
                    .state::<AppState>()
                    .progress_shown
                    .load(Ordering::SeqCst);
                if shown {
                    // Slow job: Done state in the window (checkmark,
                    // final size, Open folder). The frontend counts
                    // down and calls instant_close; a 30 s failsafe
                    // here guarantees it can never hang at 100%.
                    let state = InstantState {
                        phase: "done".to_string(),
                        title: title.clone(),
                        detail: outcome.toast_body.clone(),
                        output_path: outcome.output_path.clone(),
                        final_bytes: outcome.final_bytes,
                        ratio_percent: outcome.ratio_percent,
                        elapsed_ms: outcome.elapsed_ms,
                        queued: app
                            .state::<AppState>()
                            .instant_active
                            .load(Ordering::SeqCst)
                            .saturating_sub(1),
                    };
                    *app.state::<AppState>().instant_state.lock().unwrap() =
                        Some(state.clone());
                    let _ = app.emit("boltarc://instant", state);
                    show_progress_window(&app);
                    let app2 = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        let st = app2.state::<AppState>();
                        let still_done = st
                            .instant_state
                            .lock()
                            .unwrap()
                            .as_ref()
                            .map(|s| s.phase == "done" && s.title == title)
                            .unwrap_or(false);
                        if still_done {
                            instant_close(app2.clone());
                        }
                    });
                } else {
                    close_progress_window(&app);
                    toast(&app, &outcome.toast_body);
                    app.state::<AppState>()
                        .instant_active
                        .fetch_sub(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    maybe_exit(&app);
                }
            }
            Err(msg) if msg == "operation cancelled" => {
                close_progress_window(&app);
                toast(&app, &format!("⚡ {title} cancelled"));
                app.state::<AppState>()
                    .instant_active
                    .fetch_sub(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(200));
                maybe_exit(&app);
            }
            Err(msg) => {
                // Small error dialog (the progress window in error
                // phase). instant_active is released by instant_close.
                let detail = msg;
                set_instant_state(&app, "error", &title, &detail);
                show_progress_window(&app);
            }
        }
    });
}

enum InstantPlan {
    Compress { format: Format, output: PathBuf },
    Extract { to_folder: bool },
}

/// Show a prompt phase in the progress window and block the job
/// thread until the user replies. Returns (kind, value):
/// ("password", pw) | ("collision", "replace"|"skip") | ("close", "").
fn prompt_instant(app: &AppHandle, phase: &str, title: &str, detail: &str) -> (String, String) {
    let (tx, rx) = std::sync::mpsc::channel::<(String, String)>();
    *app.state::<AppState>().instant_reply.lock().unwrap() = Some(tx);
    set_instant_state(app, phase, title, detail);
    show_progress_window(app);
    let reply = rx
        .recv()
        .unwrap_or_else(|_| ("close".into(), String::new()));
    *app.state::<AppState>().instant_reply.lock().unwrap() = None;
    set_instant_state(app, "running", title, "");
    reply
}

#[allow(clippy::too_many_arguments)]
fn execute_instant(
    app: &AppHandle,
    title: &str,
    paths: &[PathBuf],
    plan: &InstantPlan,
    emitter: &(dyn Fn(&Progress) + Send + Sync),
    token: &CancelToken,
) -> Result<InstantOutcome, String> {
    match plan {
        InstantPlan::Compress { format, output } => {
            if paths.is_empty() {
                return Err("Nothing selected to compress.".into());
            }
            let options = CompressOptions {
                format: *format,
                level: Level::Balanced,
                overwrite: false,
                password: None,
                split_bytes: None,
            };
            let report = compress(paths, output, &options, Some(emitter), token)
                .map_err(|e| friendly_error(&e.to_string()))?;
            let name = file_name(output);
            Ok(InstantOutcome {
                output_path: report.output_path.clone(),
                final_bytes: report.bytes_out,
                ratio_percent: report.ratio_percent,
                elapsed_ms: report.elapsed_ms,
                toast_body: format!("⚡ {name} created ({})", human_bytes(report.bytes_out)),
                history: HistoryEntry {
                    kind: "compress".into(),
                    title: name,
                    detail: format!(
                        "{} files · {} → {}",
                        report.files,
                        human_bytes(report.bytes_in),
                        human_bytes(report.bytes_out)
                    ),
                    path: report.output_path.clone(),
                    timestamp_ms: now_ms(),
                },
            })
        }
        InstantPlan::Extract { to_folder } => {
            let extract_started = std::time::Instant::now();
            let mut total_files = 0u64;
            let mut total_bytes = 0u64;
            let mut last_dest = String::new();
            let mut last_name = String::new();
            for archive in paths {
                let parent = archive
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                let dest = if *to_folder {
                    let stem = archive
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "extracted".into());
                    // backup.tar.gz -> folder "backup", not "backup.tar".
                    let stem = stem.strip_suffix(".tar").unwrap_or(&stem).to_string();
                    parent.join(stem)
                } else {
                    parent
                };
                // Password / overwrite-collision prompts happen in the
                // small progress window only — never the main UI.
                let mut password: Option<String> = None;
                let mut overwrite = false;
                let mut skip_existing = false;
                let mut wrong_note = "";
                let report = loop {
                    let attempt = extract(
                        archive,
                        &dest,
                        &ExtractOptions {
                            overwrite,
                            skip_existing,
                            password: password.clone(),
                            ..Default::default()
                        },
                        Some(emitter),
                        token,
                    );
                    match attempt {
                        Ok(report) => break report,
                        Err(CoreError::PasswordRequired) | Err(CoreError::WrongPassword) => {
                            let (kind, value) = prompt_instant(app, "password", title, wrong_note);
                            if kind != "password" || value.is_empty() {
                                return Err("operation cancelled".into());
                            }
                            password = Some(value);
                            wrong_note = "wrong";
                        }
                        Err(CoreError::AlreadyExists(existing)) => {
                            let (kind, value) = prompt_instant(
                                app,
                                "collision",
                                title,
                                &existing.display().to_string(),
                            );
                            match (kind.as_str(), value.as_str()) {
                                ("collision", "replace") => overwrite = true,
                                ("collision", "skip") => skip_existing = true,
                                _ => return Err("operation cancelled".into()),
                            }
                        }
                        Err(e) => return Err(friendly_error(&e.to_string())),
                    }
                };
                total_files += report.files;
                total_bytes += report.bytes_out;
                last_dest = report.output_path.clone();
                last_name = file_name(archive);
            }
            let toast_body = if paths.len() == 1 {
                format!("⚡ {last_name} extracted — {total_files} files")
            } else {
                format!(
                    "⚡ {} archives extracted — {total_files} files",
                    paths.len()
                )
            };
            Ok(InstantOutcome {
                output_path: last_dest.clone(),
                final_bytes: total_bytes,
                ratio_percent: None,
                elapsed_ms: extract_started.elapsed().as_millis() as u64,
                toast_body,
                history: HistoryEntry {
                    kind: "extract".into(),
                    title: if paths.len() == 1 {
                        last_name
                    } else {
                        format!("{} archives", paths.len())
                    },
                    detail: format!(
                        "{total_files} files · {} extracted",
                        human_bytes(total_bytes)
                    ),
                    path: last_dest,
                    timestamp_ms: now_ms(),
                },
            })
        }
    }
}

/// Progress window reads its initial state on mount.
#[tauri::command]
fn instant_state(state: State<AppState>) -> Option<InstantState> {
    state.instant_state.lock().unwrap().clone()
}

/// Reply from the progress window prompt (password / collision).
#[tauri::command]
fn instant_reply(app: AppHandle, kind: String, value: String) {
    if let Some(tx) = app.state::<AppState>().instant_reply.lock().unwrap().take() {
        let _ = tx.send((kind, value));
    }
}

/// Retry the last instant job from the error dialog.
#[tauri::command]
fn instant_retry(app: AppHandle) {
    let intent = app.state::<AppState>().last_instant.lock().unwrap().clone();
    if let Some(intent) = intent {
        // Release the error slot, then run fresh (re-increments).
        let state = app.state::<AppState>();
        if state.instant_active.load(Ordering::SeqCst) > 0 {
            state.instant_active.fetch_sub(1, Ordering::SeqCst);
        }
        run_instant(&app, intent);
    }
}

/// Error/Done dialog dismissed: close the progress window and release
/// the instant job (exiting if this was an instant-only launch).
#[tauri::command]
fn instant_close(app: AppHandle) {
    // During a password/collision prompt, Close cancels the job; the
    // job thread then does the normal cancelled cleanup/exit.
    if let Some(tx) = app.state::<AppState>().instant_reply.lock().unwrap().take() {
        let _ = tx.send(("close".into(), String::new()));
        return;
    }
    close_progress_window(&app);
    *app.state::<AppState>().instant_state.lock().unwrap() = None;
    let state = app.state::<AppState>();
    if state.instant_active.load(Ordering::SeqCst) > 0 {
        state.instant_active.fetch_sub(1, Ordering::SeqCst);
    }
    maybe_exit(&app);
}

pub fn run() {
    let intent = launch::parse_args(std::env::args().skip(1));
    let mode = launch::launch_mode(intent.as_ref());
    // Instant intents are executed by Rust headless; they must never
    // reach the main-window frontend.
    let (initial_intent, instant_intent) = match (mode, intent) {
        (launch::LaunchMode::Instant, Some(intent)) => (None, Some(intent)),
        (_, intent) => (intent, None),
    };
    tauri::Builder::default()
        // Single instance FIRST: later launches forward their argv here
        // and exit, instead of opening another window per file.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            match launch::parse_args(args.into_iter().skip(1)) {
                // Instant verb: run it headless, do NOT raise main.
                Some(intent) if intent.is_instant() => queue_intent(app, intent),
                Some(intent) => {
                    show_main(app);
                    queue_intent(app, intent);
                }
                // Plain relaunch (app icon): show the main window.
                None => show_main(app),
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState {
            current_cancel: Mutex::new(None),
            initial_intent: Mutex::new(initial_intent),
            pending_intents: Mutex::new(Vec::new()),
            flush_scheduled: AtomicBool::new(false),
            main_shown: AtomicBool::new(false),
            instant_active: AtomicUsize::new(0),
            instant_lock: Mutex::new(()),
            instant_state: Mutex::new(None),
            instant_reply: Mutex::new(None),
            last_instant: Mutex::new(None),
            progress_generation: AtomicUsize::new(0),
            progress_shown: AtomicBool::new(false),
        })
        .setup(move |app| {
            // Main window starts hidden (visible:false in config) so an
            // instant launch never flashes it; normal launches show it.
            if let Some(intent) = instant_intent {
                queue_intent(app.handle(), intent);
            } else {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                match window.label() {
                    // Main closed while an instant job runs: after the
                    // job the process should exit, not linger hidden.
                    "main" => {
                        window
                            .state::<AppState>()
                            .main_shown
                            .store(false, Ordering::SeqCst);
                    }
                    // Progress window X: cancel while running (the job
                    // then closes it); in error phase it dismisses.
                    "progress" => {
                        let state = window.state::<AppState>();
                        let phase = state
                            .instant_state
                            .lock()
                            .unwrap()
                            .as_ref()
                            .map(|s| s.phase.clone());
                        if phase.as_deref() == Some("error")
                            || phase.as_deref() == Some("done")
                            || phase.as_deref() == Some("password")
                            || phase.as_deref() == Some("collision")
                        {
                            api.prevent_close();
                            instant_close(window.app_handle().clone());
                        } else {
                            api.prevent_close();
                            if let Some(token) = state.current_cancel.lock().unwrap().as_ref() {
                                token.cancel();
                            }
                        }
                    }
                    _ => {}
                }
            }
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
            set_paused,
            instant_retry,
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
            instant_state,
            instant_close,
            instant_reply,
            context_menu_status,
            set_context_menu,
            win11_menu_status,
            set_win11_menu,
            set_classic_menu
        ])
        .run(tauri::generate_context!())
        .expect("error while running BoltArc");
}

#[cfg(test)]
mod tests {
    use super::friendly_error;

    #[test]
    fn friendly_os_errors() {
        assert!(
            friendly_error("I/O error: There is not enough space on the disk. (os error 112)")
                .contains("disk space")
        );
        assert!(friendly_error(
            "I/O error: The process cannot access the file because it is being used by another process. (os error 32)"
        )
        .contains("locked"));
        assert!(friendly_error("I/O error: Access is denied. (os error 5)")
            .contains("Permission denied"));
        assert!(
            friendly_error("I/O error: The filename or extension is too long. (os error 206)")
                .contains("too long")
        );
        assert_eq!(
            friendly_error("ZIP error: invalid archive"),
            "ZIP error: invalid archive"
        );
    }
}
