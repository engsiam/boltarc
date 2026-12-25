//! BoltArc core engine.
//!
//! Fast, safe archive creation, listing, extraction and integrity testing.
//!
//! Supported formats:
//! - Create: ZIP (deflate, smart "store" for already-compressed media),
//!   TAR.ZST (multithreaded zstd — the flagship fast format), TAR.GZ, TAR.
//! - Open / list / extract / test: ZIP, TAR, TAR.GZ, TAR.ZST.
//!
//! Safety guarantees:
//! - Path-traversal (zip-slip) entries are rejected before anything is written.
//! - Symlink / hardlink entries in TAR archives are never created on disk.
//! - Existing files are never overwritten unless explicitly allowed.
//! - A configurable cap on total extracted size guards against zip bombs,
//!   and extreme compression ratios surface as warnings.

mod extra;

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const COPY_BUFFER: usize = 1024 * 1024;
/// Default zip-bomb guard: refuse to extract more than 100 GiB total.
pub const DEFAULT_MAX_EXTRACT_BYTES: u64 = 100 * 1024 * 1024 * 1024;
/// Warn when uncompressed size is more than this multiple of archive size.
pub const RATIO_WARNING_THRESHOLD: f64 = 100.0;

/// Extensions that are already compressed; storing them uncompressed inside a
/// ZIP is dramatically faster and loses almost nothing in size.
const STORE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "mp4", "mkv", "mov", "avi", "webm", "mp3",
    "aac", "flac", "ogg", "opus", "zip", "7z", "rar", "gz", "zst", "xz", "bz2", "docx", "xlsx",
    "pptx", "epub", "jar", "apk", "woff", "woff2", "msi", "exe", "dll", "deb", "rpm", "appimage",
    "parquet",
];

/// Disk images: often mostly already-compressed payload (a Windows
/// ISO's WIM), sometimes full of zero regions. Blanket-storing wastes
/// size, blanket-deflating wastes minutes — sample and decide.
const SAMPLE_EXTENSIONS: &[&str] = &["iso", "img", "dmg", "vhd", "vhdx", "vmdk", "qcow2"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("unsupported or unrecognized archive format: {0}")]
    UnsupportedFormat(String),
    #[error("input does not exist: {0}")]
    InputMissing(PathBuf),
    #[error("no input files given")]
    NoInputs,
    #[error("output already exists (pass overwrite to replace it): {0}")]
    AlreadyExists(PathBuf),
    #[error("refusing to extract unsafe path (path traversal): {0}")]
    UnsafePath(String),
    #[error("archive would extract {total} bytes, over the {limit} byte safety limit")]
    ExtractTooLarge { total: u64, limit: u64 },
    #[error("duplicate name in archive: {0} (rename one of the inputs)")]
    DuplicateName(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("password required: this archive is password-protected")]
    PasswordRequired,
    #[error("wrong password for this archive")]
    WrongPassword,
    #[error("creating {0} archives is not supported (extraction only)")]
    CreateNotSupported(String),
    #[error("7z error: {0}")]
    SevenZip(String),
    #[error("RAR error: {0}")]
    Rar(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Zip,
    TarZst,
    TarGz,
    Tar,
    SevenZip,
    Rar,
}

impl Format {
    pub fn extension(&self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::TarZst => "tar.zst",
            Format::TarGz => "tar.gz",
            Format::Tar => "tar",
            Format::SevenZip => "7z",
            Format::Rar => "rar",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Format::Zip => "ZIP",
            Format::TarZst => "TAR.ZST",
            Format::TarGz => "TAR.GZ",
            Format::Tar => "TAR",
            Format::SevenZip => "7Z",
            Format::Rar => "RAR",
        }
    }
    /// Infer the format from a file name's extension, if recognizable.
    pub fn from_path(path: &Path) -> Option<Format> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
            Some(Format::TarZst)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Format::TarGz)
        } else if name.ends_with(".zip") {
            Some(Format::Zip)
        } else if name.ends_with(".tar") {
            Some(Format::Tar)
        } else if name.ends_with(".7z") {
            Some(Format::SevenZip)
        } else if name.ends_with(".rar") {
            Some(Format::Rar)
        } else {
            None
        }
    }
}

/// Detect an archive's format from its extension, falling back to magic bytes.
pub fn detect_format(path: &Path) -> Result<Format> {
    if let Some(f) = Format::from_path(path) {
        return Ok(f);
    }
    let mut buf = [0u8; 8];
    let mut file = File::open(path)?;
    let n = file.read(&mut buf)?;
    let magic = &buf[..n];
    if magic.starts_with(b"PK\x03\x04") || magic.starts_with(b"PK\x05\x06") {
        Ok(Format::Zip)
    } else if magic.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Ok(Format::TarZst)
    } else if magic.starts_with(&[0x1f, 0x8b]) {
        Ok(Format::TarGz)
    } else if magic.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
        Ok(Format::SevenZip)
    } else if magic.starts_with(&[0x52, 0x61, 0x72, 0x21, 0x1a, 0x07]) {
        Ok(Format::Rar)
    } else {
        Err(Error::UnsupportedFormat(path.display().to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Fast,
    #[default]
    Balanced,
    Max,
}

impl Level {
    fn zip_level(&self) -> i64 {
        match self {
            Level::Fast => 1,
            Level::Balanced => 6,
            Level::Max => 9,
        }
    }
    fn zstd_level(&self) -> i32 {
        match self {
            Level::Fast => 1,
            Level::Balanced => 3,
            Level::Max => 19,
        }
    }
    pub(crate) fn lzma2_preset(&self) -> u32 {
        match self {
            Level::Fast => 1,
            // Preset 6 crawls on incompressible data; 5 keeps nearly
            // the same ratio at a fraction of the time.
            Level::Balanced => 5,
            Level::Max => 9,
        }
    }
    fn gzip_level(&self) -> u32 {
        match self {
            Level::Fast => 1,
            Level::Balanced => 6,
            Level::Max => 9,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CompressOptions {
    pub format: Format,
    pub level: Level,
    pub overwrite: bool,
    /// AES-256 password (ZIP only).
    pub password: Option<String>,
    /// Split the finished archive into parts of this many bytes
    /// (`name.zip.001`, `.002`, …). Joining is automatic on open.
    pub split_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ExtractOptions {
    pub overwrite: bool,
    /// Skip entries whose destination already exists (instead of
    /// failing with AlreadyExists). Ignored when `overwrite` is set.
    pub skip_existing: bool,
    pub max_total_bytes: u64,
    /// When set, extract only these entries (a folder name extracts
    /// everything under it). `None` extracts the whole archive.
    pub only: Option<Vec<String>>,
    pub password: Option<String>,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            overwrite: false,
            skip_existing: false,
            max_total_bytes: DEFAULT_MAX_EXTRACT_BYTES,
            only: None,
            password: None,
        }
    }
}

/// Cooperative job control for long operations: cancel + pause/resume.
///
/// Pause is honoured at checkpoints inside every copy loop — the worker
/// thread sleep-polls, so a paused job uses ~no CPU and does no I/O.
/// Cancel works while paused. Paused wall-clock time is tracked so
/// progress speed/ETA/elapsed can exclude it.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    /// (accumulated paused duration, current pause start if paused)
    pause_clock: Arc<Mutex<(std::time::Duration, Option<Instant>)>>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    pub fn pause(&self) {
        if !self.paused.swap(true, Ordering::SeqCst) {
            let mut clock = self.pause_clock.lock().unwrap();
            if clock.1.is_none() {
                clock.1 = Some(Instant::now());
            }
        }
    }
    pub fn resume(&self) {
        if self.paused.swap(false, Ordering::SeqCst) {
            let mut clock = self.pause_clock.lock().unwrap();
            if let Some(start) = clock.1.take() {
                clock.0 += start.elapsed();
            }
        }
    }
    pub fn set_paused(&self, paused: bool) {
        if paused {
            self.pause();
        } else {
            self.resume();
        }
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
    /// Total time spent paused so far (including an ongoing pause).
    pub fn paused_duration(&self) -> std::time::Duration {
        let clock = self.pause_clock.lock().unwrap();
        clock.0 + clock.1.map(|t| t.elapsed()).unwrap_or_default()
    }
    /// Block while paused (sleep-poll: no CPU/IO burn). Returns
    /// `Err(Cancelled)` if cancelled before or during the pause.
    pub fn checkpoint(&self) -> Result<()> {
        while self.is_paused() && !self.is_cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_file: String,
    pub files_done: u64,
    pub files_total: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    /// True while the job is paused (speed reads 0, ETA frozen out).
    pub paused: bool,
    /// Active elapsed seconds, excluding paused time.
    pub elapsed_secs: f64,
}

pub type ProgressFn<'a> = &'a (dyn Fn(&Progress) + Send + Sync);

struct ProgressState {
    bytes_done: u64,
    bytes_total: u64,
    current_file: String,
    files_done: u64,
    files_total: u64,
    started: Instant,
    last_reported: u64,
    /// (active elapsed secs, bytes_done) samples for rolling speed.
    samples: std::collections::VecDeque<(f64, u64)>,
}

pub(crate) struct Reporter<'a> {
    state: Mutex<ProgressState>,
    callback: Option<ProgressFn<'a>>,
    control: CancelToken,
}

impl<'a> Reporter<'a> {
    fn new(
        bytes_total: u64,
        files_total: u64,
        callback: Option<ProgressFn<'a>>,
        control: &CancelToken,
    ) -> Self {
        Self {
            state: Mutex::new(ProgressState {
                bytes_done: 0,
                bytes_total,
                current_file: String::new(),
                files_done: 0,
                files_total,
                started: Instant::now(),
                last_reported: 0,
                samples: std::collections::VecDeque::new(),
            }),
            callback,
            control: control.clone(),
        }
    }
    /// Active elapsed (wall clock minus paused time).
    fn active_elapsed(&self, st: &ProgressState) -> f64 {
        (st.started.elapsed() - self.control.paused_duration().min(st.started.elapsed()))
            .as_secs_f64()
    }
    /// Pause/cancel checkpoint that also tells the UI about the
    /// paused state (one emit entering pause, one leaving it).
    pub(crate) fn checkpoint(&self) -> Result<()> {
        if self.control.is_paused() && !self.control.is_cancelled() {
            self.emit(&self.state.lock().unwrap());
            let result = self.control.checkpoint();
            self.emit(&self.state.lock().unwrap());
            return result;
        }
        self.control.checkpoint()
    }
    fn emit(&self, st: &ProgressState) {
        if let Some(cb) = self.callback {
            let elapsed = self.active_elapsed(st);
            let paused = self.control.is_paused();
            // Rolling speed over the last ~3 active seconds; falls
            // back to the overall average early on. Paused time never
            // enters the samples, so resume does not crater the speed.
            let speed = if paused {
                0.0
            } else if let Some(&(t0, b0)) = st.samples.front() {
                if elapsed - t0 > 0.25 && st.bytes_done > b0 {
                    (st.bytes_done - b0) as f64 / (elapsed - t0)
                } else if elapsed > 0.05 {
                    st.bytes_done as f64 / elapsed
                } else {
                    0.0
                }
            } else if elapsed > 0.05 {
                st.bytes_done as f64 / elapsed
            } else {
                0.0
            };
            let eta = if paused {
                None
            } else if speed > 0.0 && st.bytes_total > st.bytes_done {
                Some((st.bytes_total - st.bytes_done) as f64 / speed)
            } else {
                None
            };
            cb(&Progress {
                bytes_done: st.bytes_done,
                bytes_total: st.bytes_total,
                current_file: st.current_file.clone(),
                files_done: st.files_done,
                files_total: st.files_total,
                speed_bps: speed,
                eta_secs: eta,
                paused,
                elapsed_secs: elapsed,
            });
        }
    }
    fn set_file(&self, name: &str) {
        let mut st = self.state.lock().unwrap();
        st.current_file = name.to_string();
        self.emit(&st);
    }
    fn add_bytes(&self, n: u64) {
        let mut st = self.state.lock().unwrap();
        st.bytes_done += n;
        let now = self.active_elapsed(&st);
        let done = st.bytes_done;
        if st
            .samples
            .back()
            .map(|&(t, _)| now - t >= 0.05)
            .unwrap_or(true)
        {
            st.samples.push_back((now, done));
        }
        while st.samples.len() > 2 {
            match st.samples.front() {
                Some(&(t, _)) if now - t > 3.0 => {
                    st.samples.pop_front();
                }
                _ => break,
            }
        }
        // Report at most every ~1 MiB to keep UI bridges cheap.
        if st.bytes_done - st.last_reported >= 1024 * 1024 || st.bytes_done >= st.bytes_total {
            st.last_reported = st.bytes_done;
            self.emit(&st);
        }
    }
    fn file_done(&self) {
        let mut st = self.state.lock().unwrap();
        st.files_done += 1;
        self.emit(&st);
    }
    fn finish(&self) {
        let st = self.state.lock().unwrap();
        self.emit(&st);
    }
}

/// A `Read` wrapper that reports progress and honours cancellation.
pub(crate) struct CountingReader<'a, R: Read> {
    pub(crate) inner: R,
    pub(crate) reporter: &'a Reporter<'a>,
}

impl<R: Read> Read for CountingReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reporter
            .checkpoint()
            .map_err(|_| io::Error::new(io::ErrorKind::Interrupted, "cancelled"))?;
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.reporter.add_bytes(n as u64);
        }
        Ok(n)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub compressed_size: Option<u64>,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveInfo {
    pub path: String,
    pub format: Format,
    pub entries: Vec<ArchiveEntry>,
    pub total_size: u64,
    pub archive_size: u64,
    /// archive_size / total_size as a percentage (lower = smaller archive).
    pub ratio_percent: Option<f64>,
    pub warnings: Vec<String>,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpReport {
    pub output_path: String,
    pub files: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub elapsed_ms: u64,
    pub ratio_percent: Option<f64>,
    pub skipped_links: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestReport {
    pub ok: bool,
    pub entries: u64,
    pub bytes_checked: u64,
    pub error: Option<String>,
}

pub(crate) struct Item {
    pub(crate) source: PathBuf,
    pub(crate) arc_name: String,
    pub(crate) size: u64,
    pub(crate) is_dir: bool,
}

fn arc_join(parts: &[String]) -> String {
    parts.join("/")
}

/// Walk the inputs and build the list of entries to store.
/// Directory inputs keep their folder name as the archive root; hidden files
/// are included; symlinked files are stored by content, symlinked dirs are
/// not followed (avoids cycles).
fn collect_items(inputs: &[PathBuf]) -> Result<Vec<Item>> {
    if inputs.is_empty() {
        return Err(Error::NoInputs);
    }
    let mut items: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |item: Item, items: &mut Vec<Item>| -> Result<()> {
        if !item.is_dir && !seen.insert(item.arc_name.clone()) {
            return Err(Error::DuplicateName(item.arc_name));
        }
        items.push(item);
        Ok(())
    };
    for input in inputs {
        let meta = std::fs::metadata(input).map_err(|_| Error::InputMissing(input.clone()))?;
        let root_name = input
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "archive".to_string());
        if meta.is_dir() {
            for entry in walkdir::WalkDir::new(input).follow_links(false) {
                let entry = entry.map_err(io::Error::other)?;
                let path = entry.path().to_path_buf();
                let rel = path.strip_prefix(input).unwrap_or(&path);
                let mut parts = vec![root_name.clone()];
                for c in rel.components() {
                    if let Component::Normal(os) = c {
                        parts.push(os.to_string_lossy().to_string());
                    }
                }
                let arc_name = arc_join(&parts);
                let ft = entry.file_type();
                if ft.is_dir() {
                    push(
                        Item {
                            source: path,
                            arc_name,
                            size: 0,
                            is_dir: true,
                        },
                        &mut items,
                    )?;
                } else if ft.is_file() {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    push(
                        Item {
                            source: path,
                            arc_name,
                            size,
                            is_dir: false,
                        },
                        &mut items,
                    )?;
                } else if ft.is_symlink() {
                    // Store the target's content for file symlinks; never
                    // follow directory symlinks.
                    if let Ok(target_meta) = std::fs::metadata(&path) {
                        if target_meta.is_file() {
                            push(
                                Item {
                                    source: path,
                                    arc_name,
                                    size: target_meta.len(),
                                    is_dir: false,
                                },
                                &mut items,
                            )?;
                        }
                    }
                }
            }
        } else {
            push(
                Item {
                    source: input.clone(),
                    arc_name: root_name,
                    size: meta.len(),
                    is_dir: false,
                },
                &mut items,
            )?;
        }
    }
    Ok(items)
}

fn should_store(arc_name: &str) -> bool {
    Path::new(arc_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| STORE_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// For disk images, sample four 256 KiB windows spread across the
/// file and test-deflate them: store only when compression would
/// save less than ~8% (typical for a Windows ISO), deflate when
/// there are real gains (zero regions).
fn sample_should_store(item: &Item) -> bool {
    let ext = Path::new(&item.arc_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();
    if !SAMPLE_EXTENSIONS.contains(&ext.as_str()) || item.size < 4 * 1024 * 1024 {
        return false;
    }
    use std::io::{Seek, SeekFrom};
    let Ok(mut file) = File::open(&item.source) else {
        return false;
    };
    let mut sample = Vec::with_capacity(1024 * 1024);
    let mut buf = vec![0u8; 16 * 1024];
    // Hash-spread windows: evenly spaced samples can alias with
    // periodic zero regions in disk images and miss them entirely.
    for i in 0..64u64 {
        let pos = (i.wrapping_mul(2_654_435_761) % item.size)
            .min(item.size.saturating_sub(buf.len() as u64));
        if file.seek(SeekFrom::Start(pos)).is_err() {
            return false;
        }
        let mut read = 0;
        while read < buf.len() {
            match file.read(&mut buf[read..]) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(_) => return false,
            }
        }
        sample.extend_from_slice(&buf[..read]);
    }
    if sample.is_empty() {
        return false;
    }
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    if encoder.write_all(&sample).is_err() {
        return false;
    }
    match encoder.finish() {
        Ok(compressed) => compressed.len() as f64 > sample.len() as f64 * 0.92,
        Err(_) => false,
    }
}

/// Create an archive from files/folders. On cancellation or error the
/// partial output file is removed.
pub fn compress(
    inputs: &[PathBuf],
    output: &Path,
    options: &CompressOptions,
    progress: Option<ProgressFn>,
    cancel: &CancelToken,
) -> Result<OpReport> {
    let started = Instant::now();
    if output.exists() && !options.overwrite {
        return Err(Error::AlreadyExists(output.to_path_buf()));
    }
    let items = collect_items(inputs)?;
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    let file_count = items.iter().filter(|i| !i.is_dir).count() as u64;
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if options.format == Format::Rar {
        return Err(Error::CreateNotSupported(
            options.format.label().to_string(),
        ));
    }
    if options.password.is_some() && options.format != Format::Zip {
        return Err(Error::UnsupportedFormat(
            "password protection is available for ZIP".to_string(),
        ));
    }
    let reporter = Reporter::new(total_bytes, file_count, progress, cancel);
    let result = match options.format {
        Format::Zip => compress_zip(&items, output, options, &reporter),
        Format::TarZst | Format::TarGz | Format::Tar => {
            compress_tar(&items, output, options, &reporter)
        }
        Format::SevenZip => extra::compress_7z(&items, output, options, &reporter),
        Format::Rar => unreachable!("guarded above"),
    };
    if let Err(e) = result {
        let _ = std::fs::remove_file(output);
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        return Err(e);
    }
    reporter.finish();
    let bytes_out = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    let mut output_path = output.display().to_string();
    let mut warnings = Vec::new();
    if let Some(part_bytes) = options.split_bytes.filter(|b| *b > 0) {
        if bytes_out > part_bytes {
            let parts = split_file_controlled(output, part_bytes, cancel)?;
            std::fs::remove_file(output)?;
            warnings.push(format!(
                "Split into {} parts ({} each). Open the .001 part to extract.",
                parts.len(),
                human_bytes(part_bytes)
            ));
            output_path = parts[0].display().to_string();
        }
    }
    Ok(OpReport {
        output_path,
        files: file_count,
        bytes_in: total_bytes,
        bytes_out,
        elapsed_ms: started.elapsed().as_millis() as u64,
        ratio_percent: ratio(bytes_out, total_bytes),
        skipped_links: 0,
        warnings,
    })
}

/// Split a file into `name.001`, `name.002`, … parts. Returns part paths.
pub fn split_file(path: &Path, part_bytes: u64) -> Result<Vec<PathBuf>> {
    split_file_controlled(path, part_bytes, &CancelToken::new())
}

/// `split_file` with pause/cancel checkpoints in the copy loop.
pub fn split_file_controlled(
    path: &Path,
    part_bytes: u64,
    cancel: &CancelToken,
) -> Result<Vec<PathBuf>> {
    let mut src = io::BufReader::with_capacity(COPY_BUFFER, File::open(path)?);
    let mut parts = Vec::new();
    let mut index = 1u32;
    let mut buf = vec![0u8; COPY_BUFFER];
    loop {
        let part_path = PathBuf::from(format!("{}.{:03}", path.display(), index));
        let mut out = io::BufWriter::with_capacity(COPY_BUFFER, File::create(&part_path)?);
        let mut written = 0u64;
        while written < part_bytes {
            cancel.checkpoint()?;
            let want = ((part_bytes - written) as usize).min(COPY_BUFFER);
            let n = src.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            written += n as u64;
        }
        out.flush()?;
        if written == 0 {
            std::fs::remove_file(&part_path)?;
            break;
        }
        parts.push(part_path);
        index += 1;
        if written < part_bytes {
            break;
        }
    }
    Ok(parts)
}

/// If `path` is the first part of a split archive (`name.zip.001`),
/// join all parts into a temp file and return its path. Otherwise
/// returns the path unchanged.
pub fn effective_path(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if !name.to_lowercase().ends_with(".001") {
        return Ok(path.to_path_buf());
    }
    let base = &name[..name.len() - 4];
    if Format::from_path(Path::new(base)).is_none() {
        return Ok(path.to_path_buf());
    }
    let dir = std::env::temp_dir().join("boltarc-join");
    std::fs::create_dir_all(&dir)?;
    let joined = dir.join(base);
    // Reuse a fresh-enough join: same total size as the parts.
    let mut parts = Vec::new();
    let mut total = 0u64;
    for i in 1..1000u32 {
        let part = PathBuf::from(format!("{}.{:03}", path.with_file_name(base).display(), i));
        match std::fs::metadata(&part) {
            Ok(m) => {
                total += m.len();
                parts.push(part);
            }
            Err(_) => break,
        }
    }
    if parts.len() < 2 {
        return Ok(path.to_path_buf());
    }
    if std::fs::metadata(&joined).map(|m| m.len()).unwrap_or(0) != total {
        let mut out = io::BufWriter::with_capacity(COPY_BUFFER, File::create(&joined)?);
        for part in &parts {
            let mut src = io::BufReader::with_capacity(COPY_BUFFER, File::open(part)?);
            io::copy(&mut src, &mut out)?;
        }
        out.flush()?;
    }
    Ok(joined)
}

fn ratio(out: u64, input: u64) -> Option<f64> {
    if input == 0 {
        None
    } else {
        Some(out as f64 * 100.0 / input as f64)
    }
}

fn compress_zip(
    items: &[Item],
    output: &Path,
    options: &CompressOptions,
    reporter: &Reporter,
) -> Result<()> {
    let file = File::create(output)?;
    let buffered = io::BufWriter::with_capacity(COPY_BUFFER, file);
    let mut writer = zip::ZipWriter::new(buffered);
    let mut buf = vec![0u8; COPY_BUFFER];
    for item in items {
        reporter.checkpoint()?;
        if item.is_dir {
            let opts = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            writer.add_directory(format!("{}/", item.arc_name), opts)?;
            continue;
        }
        reporter.set_file(&item.arc_name);
        let method = if should_store(&item.arc_name) || sample_should_store(item) {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        };
        let mut opts = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .unix_permissions(0o644)
            .large_file(item.size > 0xFFFF_FF00);
        if method == zip::CompressionMethod::Deflated {
            opts = opts.compression_level(Some(options.level.zip_level()));
        }
        let opts = match &options.password {
            Some(pw) if !pw.is_empty() => opts.with_aes_encryption(zip::AesMode::Aes256, pw),
            _ => opts,
        };
        writer.start_file(&item.arc_name, opts)?;
        let mut src = File::open(&item.source)?;
        loop {
            reporter.checkpoint()?;
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            reporter.add_bytes(n as u64);
        }
        reporter.file_done();
    }
    writer.finish()?.flush()?;
    Ok(())
}

fn compress_tar(
    items: &[Item],
    output: &Path,
    options: &CompressOptions,
    reporter: &Reporter,
) -> Result<()> {
    let file = File::create(output)?;
    let buffered = io::BufWriter::with_capacity(COPY_BUFFER, file);
    // Build the encoder stack for the chosen format.
    enum Sink {
        Zst(zstd::Encoder<'static, io::BufWriter<File>>),
        Gz(flate2::write::GzEncoder<io::BufWriter<File>>),
        Plain(io::BufWriter<File>),
    }
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            match self {
                Sink::Zst(e) => e.write(buf),
                Sink::Gz(e) => e.write(buf),
                Sink::Plain(e) => e.write(buf),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            match self {
                Sink::Zst(e) => e.flush(),
                Sink::Gz(e) => e.flush(),
                Sink::Plain(e) => e.flush(),
            }
        }
    }
    let sink = match options.format {
        Format::TarZst => {
            let mut encoder = zstd::Encoder::new(buffered, options.level.zstd_level())?;
            // Multithreaded compression: the flagship speed feature.
            // Cap workers: beyond ~8, job overhead eats the gain.
            let threads = std::thread::available_parallelism()
                .map(|n| (n.get() as u32).min(8))
                .unwrap_or(4);
            let _ = encoder.multithread(threads);
            if options.level == Level::Max {
                // Long-distance matching + 128 MiB window: the real
                // "ultra" size win on big files (uses more RAM).
                let _ = encoder.window_log(27);
                let _ = encoder.long_distance_matching(true);
            }
            Sink::Zst(encoder)
        }
        Format::TarGz => Sink::Gz(flate2::write::GzEncoder::new(
            buffered,
            flate2::Compression::new(options.level.gzip_level()),
        )),
        _ => Sink::Plain(buffered),
    };
    let mut builder = tar::Builder::new(sink);
    for item in items {
        reporter.checkpoint()?;
        let mut header = tar::Header::new_gnu();
        let mtime = std::fs::metadata(&item.source)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        header.set_mtime(mtime);
        if item.is_dir {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
            header.set_cksum();
            builder.append_data(&mut header, &item.arc_name, io::empty())?;
        } else {
            reporter.set_file(&item.arc_name);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_size(item.size);
            header.set_mode(0o644);
            header.set_cksum();
            let src = File::open(&item.source)?;
            let reader = CountingReader {
                inner: io::BufReader::with_capacity(COPY_BUFFER, src),
                reporter,
            };
            builder.append_data(&mut header, &item.arc_name, reader)?;
            reporter.file_done();
        }
    }
    let sink = builder.into_inner()?;
    match sink {
        Sink::Zst(e) => {
            e.finish()?.flush()?;
        }
        Sink::Gz(e) => {
            e.finish()?.flush()?;
        }
        Sink::Plain(mut w) => w.flush()?,
    }
    Ok(())
}

fn open_tar_reader(path: &Path, format: Format) -> Result<Box<dyn Read>> {
    let file = File::open(path)?;
    let buffered = io::BufReader::with_capacity(COPY_BUFFER, file);
    Ok(match format {
        Format::TarZst => Box::new(zstd::Decoder::new(buffered)?),
        Format::TarGz => Box::new(flate2::read::GzDecoder::new(buffered)),
        _ => Box::new(buffered),
    })
}

/// Validate an entry name from an archive and return the safe relative path.
/// Rejects absolute paths, `..` components and Windows drive prefixes.
fn safe_relative_path(name: &str) -> Result<PathBuf> {
    let normalized = name.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err(Error::UnsafePath(name.to_string())),
            p if p.len() == 2 && p.ends_with(':') => {
                return Err(Error::UnsafePath(name.to_string()))
            }
            p => out.push(p),
        }
    }
    if out.as_os_str().is_empty() && !name.ends_with('/') {
        return Err(Error::UnsafePath(name.to_string()));
    }
    Ok(out)
}

fn ratio_warnings(total_size: u64, archive_size: u64) -> Vec<String> {
    let mut warnings = Vec::new();
    if archive_size > 0 && total_size as f64 / archive_size as f64 > RATIO_WARNING_THRESHOLD {
        warnings.push(format!(
            "Extreme compression ratio ({:.0}:1). This can indicate a zip bomb — extract only if you trust the source.",
            total_size as f64 / archive_size as f64
        ));
    }
    warnings
}

/// List an archive's contents without extracting anything.
pub fn list(path: &Path) -> Result<ArchiveInfo> {
    list_with_password(path, None)
}

pub fn list_with_password(path: &Path, password: Option<&str>) -> Result<ArchiveInfo> {
    let effective = effective_path(path)?;
    let path = effective.as_path();
    let format = detect_format(path)?;
    let archive_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut entries = Vec::new();
    let mut encrypted = false;
    match format {
        Format::Zip => {
            let file = File::open(path)?;
            let mut archive = zip::ZipArchive::new(file)?;
            for i in 0..archive.len() {
                let entry = archive.by_index_raw(i)?;
                if entry.encrypted() {
                    encrypted = true;
                }
                entries.push(ArchiveEntry {
                    name: entry.name().to_string(),
                    size: entry.size(),
                    compressed_size: Some(entry.compressed_size()),
                    is_dir: entry.is_dir(),
                });
            }
        }
        Format::SevenZip => {
            let (list, enc) = extra::list_7z(path, password)?;
            entries = list;
            encrypted = enc;
        }
        Format::Rar => {
            let (list, enc) = extra::list_rar(path, password)?;
            entries = list;
            encrypted = enc;
        }
        _ => {
            let reader = open_tar_reader(path, format)?;
            let mut archive = tar::Archive::new(reader);
            for entry in archive.entries()? {
                let entry = entry?;
                let name = entry.path()?.to_string_lossy().replace('\\', "/");
                let is_dir = entry.header().entry_type().is_dir();
                entries.push(ArchiveEntry {
                    name,
                    size: entry.header().size()?,
                    compressed_size: None,
                    is_dir,
                });
            }
        }
    }
    let total_size: u64 = entries.iter().map(|e| e.size).sum();
    Ok(ArchiveInfo {
        path: path.display().to_string(),
        format,
        warnings: ratio_warnings(total_size, archive_size),
        entries,
        total_size,
        archive_size,
        ratio_percent: ratio(archive_size, total_size),
        encrypted,
    })
}

fn map_zip_password(e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::InvalidPassword => Error::WrongPassword,
        other => Error::Zip(other),
    }
}

fn entry_selected(name: &str, only: &Option<Vec<String>>) -> bool {
    match only {
        None => true,
        Some(list) => {
            let clean = name.trim_end_matches('/');
            list.iter().any(|sel| {
                let sel = sel.trim_end_matches('/');
                clean == sel || clean.starts_with(&format!("{sel}/"))
            })
        }
    }
}

/// Extract an archive into `dest_dir`. Everything is validated first
/// (traversal, overwrite, total-size cap) before any file is written.
/// On cancellation or error, files created by this extraction are
/// removed again (no partial orphans) — unless `overwrite` was set,
/// where replaced files cannot be restored and extracted files stay.
pub fn extract(
    path: &Path,
    dest_dir: &Path,
    options: &ExtractOptions,
    progress: Option<ProgressFn>,
    cancel: &CancelToken,
) -> Result<OpReport> {
    // Snapshot which destinations already exist, so cleanup only ever
    // removes files this extraction created.
    let mut created_files: Vec<PathBuf> = Vec::new();
    let mut created_dirs: Vec<PathBuf> = Vec::new();
    // List once and hand it to extract_inner: for TAR formats listing
    // decompresses the archive, so listing twice doubled that cost.
    let listed = list_with_password(path, options.password.as_deref()).ok();
    if !options.overwrite {
        if let Some(info) = &listed {
            for entry in &info.entries {
                if !entry_selected(&entry.name, &options.only) {
                    continue;
                }
                if let Ok(rel) = safe_relative_path(&entry.name) {
                    let dest = dest_dir.join(&rel);
                    if entry.is_dir {
                        if !dest.exists() {
                            created_dirs.push(dest);
                        }
                    } else if !dest.exists() {
                        created_files.push(dest.clone());
                        let mut parent = dest.parent().map(|p| p.to_path_buf());
                        while let Some(dir) = parent {
                            if dir == dest_dir || dir.exists() {
                                break;
                            }
                            created_dirs.push(dir.clone());
                            parent = dir.parent().map(|p| p.to_path_buf());
                        }
                    }
                }
            }
        }
    }
    let dest_existed = dest_dir.exists();
    let result = extract_inner(path, dest_dir, options, progress, cancel, listed);
    if result.is_err() && !options.overwrite {
        for file in &created_files {
            let _ = std::fs::remove_file(file);
        }
        created_dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        created_dirs.dedup();
        for dir in &created_dirs {
            let _ = std::fs::remove_dir(dir); // only succeeds when empty
        }
        if !dest_existed {
            let _ = std::fs::remove_dir(dest_dir);
        }
    }
    result
}

fn extract_inner(
    path: &Path,
    dest_dir: &Path,
    options: &ExtractOptions,
    progress: Option<ProgressFn>,
    cancel: &CancelToken,
    listed: Option<ArchiveInfo>,
) -> Result<OpReport> {
    let started = Instant::now();
    let effective = effective_path(path)?;
    let path = effective.as_path();
    let format = detect_format(path)?;
    let archive_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let info = match listed {
        Some(info) => info,
        None => list_with_password(path, options.password.as_deref())?,
    };
    if info.encrypted
        && options
            .password
            .as_deref()
            .map(|p| p.is_empty())
            .unwrap_or(true)
    {
        return Err(Error::PasswordRequired);
    }

    // Pre-scan: validate every entry before writing a single byte.
    let mut total: u64 = 0;
    for entry in &info.entries {
        let _ = safe_relative_path(&entry.name)?;
        if entry_selected(&entry.name, &options.only) {
            total = total.saturating_add(entry.size);
        }
    }
    if total > options.max_total_bytes {
        return Err(Error::ExtractTooLarge {
            total,
            limit: options.max_total_bytes,
        });
    }
    if !options.overwrite && !options.skip_existing {
        for entry in &info.entries {
            if entry.is_dir || !entry_selected(&entry.name, &options.only) {
                continue;
            }
            let dest = dest_dir.join(safe_relative_path(&entry.name)?);
            if dest.exists() {
                return Err(Error::AlreadyExists(dest));
            }
        }
    }

    std::fs::create_dir_all(dest_dir)?;
    let file_count = info
        .entries
        .iter()
        .filter(|e| !e.is_dir && entry_selected(&e.name, &options.only))
        .count() as u64;
    let reporter = Reporter::new(total, file_count, progress, cancel);
    let mut skipped_links = 0u64;
    let mut extracted_files = 0u64;

    match format {
        Format::Zip => {
            let file = File::open(path)?;
            let mut archive = zip::ZipArchive::new(file)?;
            let mut buf = vec![0u8; COPY_BUFFER];
            for i in 0..archive.len() {
                reporter.checkpoint()?;
                let mut entry = match &options.password {
                    Some(pw) if !pw.is_empty() => archive
                        .by_index_decrypt(i, pw.as_bytes())
                        .map_err(map_zip_password)?,
                    _ => archive.by_index(i)?,
                };
                if !entry_selected(entry.name(), &options.only) {
                    continue;
                }
                let rel = safe_relative_path(entry.name())?;
                let dest = dest_dir.join(&rel);
                if entry.is_dir() {
                    std::fs::create_dir_all(&dest)?;
                    continue;
                }
                if options.skip_existing && !options.overwrite && dest.exists() {
                    reporter.add_bytes(entry.size());
                    reporter.file_done();
                    continue;
                }
                reporter.set_file(entry.name());
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out = io::BufWriter::with_capacity(COPY_BUFFER, File::create(&dest)?);
                loop {
                    reporter.checkpoint()?;
                    let n = entry.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    reporter.add_bytes(n as u64);
                }
                out.flush()?;
                extracted_files += 1;
                reporter.file_done();
            }
        }
        Format::SevenZip => {
            extracted_files = extra::extract_7z(path, dest_dir, options, &reporter, cancel)?;
        }
        Format::Rar => {
            extracted_files = extra::extract_rar(path, dest_dir, options, &reporter)?;
        }
        _ => {
            let reader = open_tar_reader(path, format)?;
            let mut archive = tar::Archive::new(reader);
            let mut buf = vec![0u8; COPY_BUFFER];
            for entry in archive.entries()? {
                reporter.checkpoint()?;
                let mut entry = entry?;
                let name = entry.path()?.to_string_lossy().replace('\\', "/");
                if !entry_selected(&name, &options.only) {
                    continue;
                }
                let entry_type = entry.header().entry_type();
                if entry_type.is_symlink() || entry_type.is_hard_link() {
                    // Never create links from an archive: classic escape hatch.
                    skipped_links += 1;
                    continue;
                }
                let rel = safe_relative_path(&name)?;
                let dest = dest_dir.join(&rel);
                if entry_type.is_dir() {
                    std::fs::create_dir_all(&dest)?;
                    continue;
                }
                if !entry_type.is_file() {
                    continue;
                }
                if options.skip_existing && !options.overwrite && dest.exists() {
                    reporter.add_bytes(entry.header().size().unwrap_or(0));
                    reporter.file_done();
                    continue;
                }
                reporter.set_file(&name);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out = io::BufWriter::with_capacity(COPY_BUFFER, File::create(&dest)?);
                loop {
                    reporter.checkpoint()?;
                    let n = entry.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    reporter.add_bytes(n as u64);
                }
                out.flush()?;
                extracted_files += 1;
                reporter.file_done();
            }
        }
    }
    reporter.finish();
    Ok(OpReport {
        output_path: dest_dir.display().to_string(),
        files: extracted_files,
        bytes_in: archive_size,
        bytes_out: total,
        elapsed_ms: started.elapsed().as_millis() as u64,
        ratio_percent: ratio(archive_size, total),
        skipped_links,
        warnings: info.warnings,
    })
}

/// Verify archive integrity by reading every entry end-to-end
/// (ZIP CRCs are validated by the reader).
pub fn test(path: &Path) -> Result<TestReport> {
    test_with_password(path, None)
}

pub fn test_with_password(path: &Path, password: Option<&str>) -> Result<TestReport> {
    let effective = effective_path(path)?;
    let path = effective.as_path();
    let format = detect_format(path)?;
    if matches!(format, Format::SevenZip | Format::Rar) {
        let outcome = if format == Format::SevenZip {
            extra::test_7z(path, password)
        } else {
            extra::test_rar(path, password)
        };
        return Ok(match outcome {
            Ok((entries, bytes)) => TestReport {
                ok: true,
                entries,
                bytes_checked: bytes,
                error: None,
            },
            Err(e) => TestReport {
                ok: false,
                entries: 0,
                bytes_checked: 0,
                error: Some(e.to_string()),
            },
        });
    }
    let mut entries = 0u64;
    let mut bytes = 0u64;
    let mut buf = vec![0u8; COPY_BUFFER];
    let check = |result: io::Result<u64>| -> std::result::Result<u64, String> {
        result.map_err(|e| e.to_string())
    };
    let outcome: std::result::Result<(), String> = (|| {
        match format {
            Format::Zip => {
                let file = File::open(path).map_err(|e| e.to_string())?;
                let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
                for i in 0..archive.len() {
                    let mut entry = match password {
                        Some(pw) if !pw.is_empty() => archive
                            .by_index_decrypt(i, pw.as_bytes())
                            .map_err(|e| map_zip_password(e).to_string())?,
                        _ => archive.by_index(i).map_err(|e| e.to_string())?,
                    };
                    if entry.is_dir() {
                        continue;
                    }
                    let mut read_total = 0u64;
                    loop {
                        let n = check(entry.read(&mut buf).map(|n| n as u64))?;
                        if n == 0 {
                            break;
                        }
                        read_total += n;
                    }
                    if read_total != entry.size() {
                        return Err(format!(
                            "size mismatch in {}: expected {}, read {}",
                            entry.name(),
                            entry.size(),
                            read_total
                        ));
                    }
                    entries += 1;
                    bytes += read_total;
                }
            }
            _ => {
                let reader = open_tar_reader(path, format).map_err(|e| e.to_string())?;
                let mut archive = tar::Archive::new(reader);
                let iter = archive.entries().map_err(|e| e.to_string())?;
                for entry in iter {
                    let mut entry = entry.map_err(|e| e.to_string())?;
                    if !entry.header().entry_type().is_file() {
                        continue;
                    }
                    let expected = entry.header().size().map_err(|e| e.to_string())?;
                    let mut read_total = 0u64;
                    loop {
                        let n = check(entry.read(&mut buf).map(|n| n as u64))?;
                        if n == 0 {
                            break;
                        }
                        read_total += n;
                    }
                    if read_total != expected {
                        return Err(format!(
                            "size mismatch: expected {expected}, read {read_total}"
                        ));
                    }
                    entries += 1;
                    bytes += read_total;
                }
            }
        }
        Ok(())
    })();
    Ok(match outcome {
        Ok(()) => TestReport {
            ok: true,
            entries,
            bytes_checked: bytes,
            error: None,
        },
        Err(message) => TestReport {
            ok: false,
            entries,
            bytes_checked: bytes,
            error: Some(message),
        },
    })
}

/// Read one entry's bytes (for previews), capped at `max_bytes`.
/// Returns the bytes and whether they were truncated.
pub fn read_entry(
    path: &Path,
    entry_name: &str,
    max_bytes: u64,
    password: Option<&str>,
) -> Result<(Vec<u8>, bool)> {
    let effective = effective_path(path)?;
    let path = effective.as_path();
    let format = detect_format(path)?;
    match format {
        Format::SevenZip => return extra::read_entry_7z(path, entry_name, max_bytes, password),
        Format::Rar => {
            let temp = extra::extract_entry_rar_to_temp(path, entry_name, password)?;
            let mut file = File::open(&temp)?;
            let mut out = Vec::new();
            Read::by_ref(&mut file)
                .take(max_bytes + 1)
                .read_to_end(&mut out)?;
            let truncated = out.len() as u64 > max_bytes;
            out.truncate(max_bytes as usize);
            return Ok((out, truncated));
        }
        _ => {}
    }
    let mut out = Vec::new();
    let mut truncated = false;
    let take = |reader: &mut dyn Read, out: &mut Vec<u8>| -> Result<bool> {
        let mut limited = reader.take(max_bytes + 1);
        limited.read_to_end(out)?;
        if out.len() as u64 > max_bytes {
            out.truncate(max_bytes as usize);
            return Ok(true);
        }
        Ok(false)
    };
    match format {
        Format::Zip => {
            let file = File::open(path)?;
            let mut archive = zip::ZipArchive::new(file)?;
            let mut entry = match password {
                Some(pw) if !pw.is_empty() => archive
                    .by_name_decrypt(entry_name, pw.as_bytes())
                    .map_err(map_zip_password)?,
                _ => archive.by_name(entry_name).map_err(|_| {
                    Error::UnsupportedFormat(format!("entry not found: {entry_name}"))
                })?,
            };
            truncated = take(&mut entry, &mut out)?;
        }
        _ => {
            let reader = open_tar_reader(path, format)?;
            let mut archive = tar::Archive::new(reader);
            let mut found = false;
            for entry in archive.entries()? {
                let mut entry = entry?;
                let name = entry.path()?.to_string_lossy().replace('\\', "/");
                if name == entry_name {
                    truncated = take(&mut entry, &mut out)?;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(Error::UnsupportedFormat(format!(
                    "entry not found: {entry_name}"
                )));
            }
        }
    }
    Ok((out, truncated))
}

/// SHA-256 of one entry inside an archive, hex-encoded (streamed).
pub fn sha256_entry(path: &Path, entry_name: &str, password: Option<&str>) -> Result<String> {
    let effective = effective_path(path)?;
    let path = effective.as_path();
    let format = detect_format(path)?;
    match format {
        Format::SevenZip => {
            let (bytes, _) = extra::read_entry_7z(path, entry_name, u64::MAX, password)?;
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            return Ok(format!("{:x}", hasher.finalize()));
        }
        Format::Rar => {
            let temp = extra::extract_entry_rar_to_temp(path, entry_name, password)?;
            return sha256_file(&temp);
        }
        _ => {}
    }
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; COPY_BUFFER];
    let mut hash_reader = |reader: &mut dyn Read, hasher: &mut Sha256| -> Result<()> {
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(())
    };
    match format {
        Format::Zip => {
            let file = File::open(path)?;
            let mut archive = zip::ZipArchive::new(file)?;
            let mut entry = match password {
                Some(pw) if !pw.is_empty() => archive
                    .by_name_decrypt(entry_name, pw.as_bytes())
                    .map_err(map_zip_password)?,
                _ => archive.by_name(entry_name).map_err(|_| {
                    Error::UnsupportedFormat(format!("entry not found: {entry_name}"))
                })?,
            };
            hash_reader(&mut entry, &mut hasher)?;
        }
        _ => {
            let reader = open_tar_reader(path, format)?;
            let mut archive = tar::Archive::new(reader);
            let mut found = false;
            for entry in archive.entries()? {
                let mut entry = entry?;
                let name = entry.path()?.to_string_lossy().replace('\\', "/");
                if name == entry_name {
                    hash_reader(&mut entry, &mut hasher)?;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(Error::UnsupportedFormat(format!(
                    "entry not found: {entry_name}"
                )));
            }
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// SHA-256 of a file, hex-encoded. Streamed, so huge archives are fine.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = io::BufReader::with_capacity(COPY_BUFFER, File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; COPY_BUFFER];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Human-friendly byte size, e.g. `12.4 MB`.
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// One filename match inside an archive (Search view).
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub archive: String,
    pub entry: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    pub archives_indexed: u64,
    pub entries_indexed: u64,
    pub skipped: u64,
}

/// Index every archive under `folder` (recursively) and search entry
/// filenames for `query` (case-insensitive substring). Archives that
/// cannot be listed (corrupt, encrypted headers) are counted as skipped.
pub fn search_archives(folder: &Path, query: &str) -> Result<SearchResult> {
    let needle = query.trim().to_lowercase();
    let mut result = SearchResult {
        hits: Vec::new(),
        archives_indexed: 0,
        entries_indexed: 0,
        skipped: 0,
    };
    for entry in walkdir::WalkDir::new(folder).follow_links(false) {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if Format::from_path(path).is_none() {
            continue;
        }
        match list(path) {
            Ok(info) => {
                result.archives_indexed += 1;
                result.entries_indexed += info.entries.len() as u64;
                if !needle.is_empty() {
                    for e in &info.entries {
                        if !e.is_dir && e.name.to_lowercase().contains(&needle) {
                            result.hits.push(SearchHit {
                                archive: path.display().to_string(),
                                entry: e.name.clone(),
                                size: e.size,
                            });
                        }
                    }
                }
            }
            Err(_) => result.skipped += 1,
        }
    }
    result.hits.sort_by(|a, b| a.entry.cmp(&b.entry));
    result.hits.truncate(1000);
    Ok(result)
}

/// Selection analysis for the smart-compress hint + duplicate warning.
#[derive(Debug, Clone, Serialize)]
pub struct SelectionAnalysis {
    pub total_bytes: u64,
    pub media_bytes: u64,
    pub file_count: u64,
    pub duplicate_files: u64,
    pub duplicate_bytes: u64,
}

pub fn analyze_selection(inputs: &[PathBuf]) -> Result<SelectionAnalysis> {
    let items = collect_items(inputs)?;
    let mut total = 0u64;
    let mut media = 0u64;
    let mut files = 0u64;
    let mut by_size: std::collections::HashMap<u64, Vec<PathBuf>> =
        std::collections::HashMap::new();
    for item in &items {
        if item.is_dir {
            continue;
        }
        files += 1;
        total += item.size;
        if should_store(&item.arc_name) {
            media += item.size;
        }
        if item.size > 0 {
            by_size
                .entry(item.size)
                .or_default()
                .push(item.source.clone());
        }
    }
    let mut duplicate_files = 0u64;
    let mut duplicate_bytes = 0u64;
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut by_hash: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
        for path in &paths {
            if let Ok(hash) = sha256_file(path) {
                *by_hash.entry(hash).or_default() += 1;
            }
        }
        for count in by_hash.values() {
            if *count > 1 {
                duplicate_files += count - 1;
                duplicate_bytes += (count - 1) * size;
            }
        }
    }
    Ok(SelectionAnalysis {
        total_bytes: total,
        media_bytes: media,
        file_count: files,
        duplicate_files,
        duplicate_bytes,
    })
}
