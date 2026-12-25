//! 7z and RAR reading (list / extract / test / preview).
//!
//! Extraction only — BoltArc never creates 7z or RAR archives
//! (RAR creation is proprietary and will never be implemented).
//! Same safety rules as the main engine: traversal paths are rejected
//! by the caller before anything is written, size caps are pre-checked
//! from the listing, and links are never created.

use crate::{
    entry_selected, safe_relative_path, ArchiveEntry, CancelToken, CompressOptions, CountingReader,
    Error, ExtractOptions, Item, Level, Reporter, Result,
};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

// unrar_sys (C++ unrar) calls registry/token/crypto APIs on Windows;
// advapi32 is not linked by default in a plain Rust binary.
#[cfg(target_os = "windows")]
#[link(name = "advapi32")]
extern "system" {}

fn sevenz_password(password: Option<&str>) -> sevenz_rust2::Password {
    match password {
        Some(pw) if !pw.is_empty() => sevenz_rust2::Password::from(pw),
        _ => sevenz_rust2::Password::empty(),
    }
}

fn map_sevenz(e: sevenz_rust2::Error, password: Option<&str>) -> Error {
    let msg = e.to_string();
    let lower = msg.to_lowercase();
    if lower.contains("password") || lower.contains("decrypt") || lower.contains("aes") {
        if password.map(|p| !p.is_empty()).unwrap_or(false) {
            Error::WrongPassword
        } else {
            Error::PasswordRequired
        }
    } else {
        Error::SevenZip(msg)
    }
}

pub(crate) fn list_7z(path: &Path, password: Option<&str>) -> Result<(Vec<ArchiveEntry>, bool)> {
    let reader = sevenz_rust2::ArchiveReader::open(path, sevenz_password(password))
        .map_err(|e| map_sevenz(e, password))?;
    let archive = reader.archive();
    let mut encrypted = false;
    let entries = archive
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if archive.is_file_encrypted(i) {
                encrypted = true;
            }
            ArchiveEntry {
                name: f.name.replace('\\', "/"),
                size: f.size,
                compressed_size: if f.compressed_size > 0 {
                    Some(f.compressed_size)
                } else {
                    None
                },
                is_dir: f.is_directory,
            }
        })
        .collect();
    Ok((entries, encrypted))
}

pub(crate) fn extract_7z(
    path: &Path,
    dest_dir: &Path,
    options: &ExtractOptions,
    reporter: &Reporter,
    cancel: &CancelToken,
) -> Result<u64> {
    let password = options.password.as_deref();
    let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_password(password))
        .map_err(|e| map_sevenz(e, password))?;
    let mut extracted = 0u64;
    let mut failure: Option<Error> = None;
    let mut buf = vec![0u8; crate::COPY_BUFFER];
    let result = reader.for_each_entries(|entry, entry_reader| {
        if reporter.checkpoint().is_err() {
            failure = Some(Error::Cancelled);
            return Ok(false);
        }
        let name = entry.name.replace('\\', "/");
        if entry.is_directory || !entry_selected(&name, &options.only) {
            return Ok(true);
        }
        let rel = match safe_relative_path(&name) {
            Ok(r) => r,
            Err(e) => {
                failure = Some(e);
                return Ok(false);
            }
        };
        let dest = dest_dir.join(&rel);
        if options.skip_existing && !options.overwrite && dest.exists() {
            reporter.add_bytes(entry.size);
            reporter.file_done();
            return Ok(true);
        }
        if let Some(parent) = dest.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                failure = Some(Error::Io(e));
                return Ok(false);
            }
        }
        reporter.set_file(&name);
        let write_result = (|| -> io::Result<()> {
            let mut out =
                io::BufWriter::with_capacity(crate::COPY_BUFFER, std::fs::File::create(&dest)?);
            loop {
                reporter
                    .checkpoint()
                    .map_err(|_| io::Error::new(io::ErrorKind::Interrupted, "cancelled"))?;
                let n = entry_reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                reporter.add_bytes(n as u64);
            }
            out.flush()
        })();
        match write_result {
            Ok(()) => {
                extracted += 1;
                reporter.file_done();
                Ok(true)
            }
            Err(e) => {
                failure = Some(if cancel.is_cancelled() {
                    Error::Cancelled
                } else {
                    Error::Io(e)
                });
                Ok(false)
            }
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    result.map_err(|e| map_sevenz(e, password))?;
    Ok(extracted)
}

pub(crate) fn test_7z(path: &Path, password: Option<&str>) -> Result<(u64, u64)> {
    let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_password(password))
        .map_err(|e| map_sevenz(e, password))?;
    let mut entries = 0u64;
    let mut bytes = 0u64;
    let mut buf = vec![0u8; crate::COPY_BUFFER];
    reader
        .for_each_entries(|entry, entry_reader| {
            if entry.is_directory {
                return Ok(true);
            }
            loop {
                let n = entry_reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                bytes += n as u64;
            }
            entries += 1;
            Ok(true)
        })
        .map_err(|e| map_sevenz(e, password))?;
    Ok((entries, bytes))
}

pub(crate) fn read_entry_7z(
    path: &Path,
    entry_name: &str,
    max_bytes: u64,
    password: Option<&str>,
) -> Result<(Vec<u8>, bool)> {
    let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_password(password))
        .map_err(|e| map_sevenz(e, password))?;
    let mut found: Option<(Vec<u8>, bool)> = None;
    reader
        .for_each_entries(|entry, entry_reader| {
            if entry.name.replace('\\', "/") == entry_name && !entry.is_directory {
                let mut out = Vec::new();
                entry_reader
                    .take(max_bytes + 1)
                    .read_to_end(&mut out)
                    .map_err(|e| sevenz_rust2::Error::Io(e, "read entry".into()))?;
                let truncated = out.len() as u64 > max_bytes;
                out.truncate(max_bytes as usize);
                found = Some((out, truncated));
                return Ok(false);
            }
            Ok(true)
        })
        .map_err(|e| map_sevenz(e, password))?;
    found.ok_or_else(|| Error::UnsupportedFormat(format!("entry not found: {entry_name}")))
}

// ---------------------------------------------------------------- RAR ---

fn map_rar(e: unrar::error::UnrarError, password: Option<&str>) -> Error {
    let msg = e.to_string();
    let lower = msg.to_lowercase();
    if lower.contains("password") || lower.contains("encrypted") {
        if password.map(|p| !p.is_empty()).unwrap_or(false) {
            Error::WrongPassword
        } else {
            Error::PasswordRequired
        }
    } else {
        Error::Rar(msg)
    }
}

fn rar_archive<'a>(path: &'a Path, password: Option<&'a str>) -> unrar::Archive<'a> {
    match password {
        Some(pw) if !pw.is_empty() => unrar::Archive::with_password(path, pw),
        _ => unrar::Archive::new(path),
    }
}

pub(crate) fn list_rar(path: &Path, password: Option<&str>) -> Result<(Vec<ArchiveEntry>, bool)> {
    let archive = rar_archive(path, password)
        .open_for_listing()
        .map_err(|e| map_rar(e, password))?;
    let mut entries = Vec::new();
    let mut encrypted = false;
    for entry in archive {
        let entry = entry.map_err(|e| map_rar(e, password))?;
        if entry.is_encrypted() {
            encrypted = true;
        }
        entries.push(ArchiveEntry {
            name: entry.filename.to_string_lossy().replace('\\', "/"),
            size: entry.unpacked_size,
            compressed_size: None,
            is_dir: entry.is_directory(),
        });
    }
    Ok((entries, encrypted))
}

pub(crate) fn extract_rar(
    path: &Path,
    dest_dir: &Path,
    options: &ExtractOptions,
    reporter: &Reporter,
) -> Result<u64> {
    let password = options.password.as_deref();
    let mut archive = rar_archive(path, password)
        .open_for_processing()
        .map_err(|e| map_rar(e, password))?;
    let mut extracted = 0u64;
    loop {
        reporter.checkpoint()?;
        let Some(header) = archive.read_header().map_err(|e| map_rar(e, password))? else {
            break;
        };
        let entry = header.entry();
        let name = entry.filename.to_string_lossy().replace('\\', "/");
        let is_dir = entry.is_directory();
        let size = entry.unpacked_size;
        if is_dir || !entry_selected(&name, &options.only) {
            archive = header.skip().map_err(|e| map_rar(e, password))?;
            continue;
        }
        let rel = safe_relative_path(&name)?;
        let dest = dest_dir.join(&rel);
        if options.skip_existing && !options.overwrite && dest.exists() {
            archive = header.skip().map_err(|e| map_rar(e, password))?;
            reporter.add_bytes(size);
            reporter.file_done();
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        reporter.set_file(&name);
        archive = header.extract_to(&dest).map_err(|e| map_rar(e, password))?;
        reporter.add_bytes(size);
        reporter.file_done();
        extracted += 1;
    }
    Ok(extracted)
}

pub(crate) fn test_rar(path: &Path, password: Option<&str>) -> Result<(u64, u64)> {
    let mut archive = rar_archive(path, password)
        .open_for_processing()
        .map_err(|e| map_rar(e, password))?;
    let mut entries = 0u64;
    let mut bytes = 0u64;
    loop {
        let Some(header) = archive.read_header().map_err(|e| map_rar(e, password))? else {
            break;
        };
        if header.entry().is_directory() {
            archive = header.skip().map_err(|e| map_rar(e, password))?;
            continue;
        }
        let (data, rest) = header.read().map_err(|e| map_rar(e, password))?;
        bytes += data.len() as u64;
        entries += 1;
        archive = rest;
    }
    Ok((entries, bytes))
}

/// Extract one RAR entry to a temp file (for preview / hashing without
/// loading huge entries into memory more than once).
pub(crate) fn extract_entry_rar_to_temp(
    path: &Path,
    entry_name: &str,
    password: Option<&str>,
) -> Result<PathBuf> {
    let mut archive = rar_archive(path, password)
        .open_for_processing()
        .map_err(|e| map_rar(e, password))?;
    loop {
        let Some(header) = archive.read_header().map_err(|e| map_rar(e, password))? else {
            break;
        };
        let name = header.entry().filename.to_string_lossy().replace('\\', "/");
        if name == entry_name && !header.entry().is_directory() {
            let dir = std::env::temp_dir().join("boltarc-entry");
            std::fs::create_dir_all(&dir)?;
            let dest = dir.join(Path::new(entry_name).file_name().unwrap_or_default());
            header.extract_to(&dest).map_err(|e| map_rar(e, password))?;
            return Ok(dest);
        }
        archive = header.skip().map_err(|e| map_rar(e, password))?;
    }
    Err(Error::UnsupportedFormat(format!(
        "entry not found: {entry_name}"
    )))
}

/// Create a 7z archive (LZMA2). Level mapping: Fast preset 1,
/// Balanced preset 6, Max preset 9 with a 64 MiB dictionary and
/// longest match search — smallest size, much slower, more RAM.
/// Pause/cancel ride the CountingReader checkpoints; entries are
/// non-solid (one block per file) so progress stays exact.
pub(crate) fn compress_7z(
    items: &[Item],
    output: &Path,
    options: &CompressOptions,
    reporter: &Reporter,
) -> Result<()> {
    let file = std::fs::File::create(output)?;
    let buffered = io::BufWriter::with_capacity(crate::COPY_BUFFER, file);
    let mut writer =
        sevenz_rust2::ArchiveWriter::new(buffered).map_err(|e| Error::SevenZip(e.to_string()))?;
    let mut lzma2 =
        sevenz_rust2::encoder_options::Lzma2Options::from_level(options.level.lzma2_preset());
    if options.level == Level::Max {
        lzma2.set_dictionary_size(64 * 1024 * 1024);
        lzma2.set_nice_len(273);
    }
    writer.set_content_methods(vec![lzma2.into()]);
    for item in items {
        reporter.checkpoint()?;
        if item.is_dir {
            let entry = sevenz_rust2::ArchiveEntry::new_directory(&item.arc_name);
            writer
                .push_archive_entry(entry, None::<io::Empty>)
                .map_err(|e| Error::SevenZip(e.to_string()))?;
            continue;
        }
        reporter.set_file(&item.arc_name);
        let src = std::fs::File::open(&item.source)?;
        let reader = CountingReader {
            inner: io::BufReader::with_capacity(crate::COPY_BUFFER, src),
            reporter,
        };
        let mut entry = sevenz_rust2::ArchiveEntry::new_file(&item.arc_name);
        entry.size = item.size;
        writer
            .push_archive_entry(entry, Some(reader))
            .map_err(|e| {
                if reporter.checkpoint().is_err() {
                    Error::Cancelled
                } else {
                    Error::SevenZip(e.to_string())
                }
            })?;
        reporter.file_done();
    }
    writer
        .finish()
        .map_err(|e| Error::SevenZip(e.to_string()))?
        .flush()?;
    Ok(())
}
