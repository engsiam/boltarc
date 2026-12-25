//! BoltArc CLI — the same engine as the desktop app, for terminals,
//! scripts and contributors.
//!
//! Examples:
//!   boltarc compress photos/ notes.txt -o backup.tar.zst
//!   boltarc list backup.tar.zst
//!   boltarc test backup.zip
//!   boltarc extract backup.zip -d ./restored
//!   boltarc bench ./some-folder

use boltarc_core::*;
use clap::{Parser, Subcommand, ValueEnum};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Parser)]
#[command(
    name = "boltarc",
    version,
    about = "BoltArc — fast, free, open-source archiving (ZIP / TAR.ZST / TAR.GZ, extract 7Z / RAR)",
    long_about = "BoltArc by Md. Shohrab Hossain / INFINISOFT TECHNOLOGY. \
                  No ads, no nagware, MIT licensed. https://github.com/engsiam/boltarc"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum LevelArg {
    Fast,
    Balanced,
    Max,
}

impl From<LevelArg> for Level {
    fn from(l: LevelArg) -> Level {
        match l {
            LevelArg::Fast => Level::Fast,
            LevelArg::Balanced => Level::Balanced,
            LevelArg::Max => Level::Max,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FormatArg {
    Zip,
    TarZst,
    TarGz,
    Tar,
    #[value(name = "7z")]
    SevenZip,
}

impl From<FormatArg> for Format {
    fn from(f: FormatArg) -> Format {
        match f {
            FormatArg::Zip => Format::Zip,
            FormatArg::TarZst => Format::TarZst,
            FormatArg::TarGz => Format::TarGz,
            FormatArg::Tar => Format::Tar,
            FormatArg::SevenZip => Format::SevenZip,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Compress files/folders into an archive (format inferred from -o extension)
    Compress {
        /// Files and folders to archive
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output archive path, e.g. backup.zip or backup.tar.zst
        #[arg(short, long)]
        output: PathBuf,
        /// Force a format instead of inferring from the extension
        #[arg(long, value_enum)]
        format: Option<FormatArg>,
        /// Compression level
        #[arg(long, value_enum, default_value = "balanced")]
        level: LevelArg,
        /// Replace the output file if it exists
        #[arg(long)]
        overwrite: bool,
        /// AES-256 password (ZIP only)
        #[arg(long)]
        password: Option<String>,
        /// Split into parts of this many MiB (name.zip.001, .002, …)
        #[arg(long)]
        split_mb: Option<u64>,
    },
    /// Extract an archive
    Extract {
        archive: PathBuf,
        /// Destination folder (default: current folder)
        #[arg(short, long, default_value = ".")]
        dest: PathBuf,
        /// Overwrite existing files
        #[arg(long)]
        overwrite: bool,
        /// Safety cap on total extracted size, in MiB
        #[arg(long)]
        max_size_mb: Option<u64>,
        /// Password for encrypted archives
        #[arg(long)]
        password: Option<String>,
    },
    /// List archive contents without extracting
    List {
        archive: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Verify archive integrity (CRC / read-through)
    Test {
        archive: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Search filenames inside every archive in a folder
    Search {
        /// Folder to scan (recursively)
        folder: PathBuf,
        /// Filename substring to find
        query: String,
    },
    /// Print the SHA-256 of a file
    Sha256 { file: PathBuf },
    /// Benchmark every format/level against your own files (nothing is kept)
    Bench {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
}

fn progress_printer() -> impl Fn(&Progress) + Send + Sync {
    let last = std::sync::Mutex::new(Instant::now() - std::time::Duration::from_secs(1));
    move |p: &Progress| {
        let mut last = last.lock().unwrap();
        if last.elapsed().as_millis() < 100 && p.bytes_done < p.bytes_total {
            return;
        }
        *last = Instant::now();
        let pct = if p.bytes_total > 0 {
            p.bytes_done as f64 * 100.0 / p.bytes_total as f64
        } else {
            100.0
        };
        eprint!(
            "\r  {:5.1}%  {} / {}  {:>8}/s  {}",
            pct,
            human_bytes(p.bytes_done),
            human_bytes(p.bytes_total),
            human_bytes(p.speed_bps as u64),
            truncate(&p.current_file, 48)
        );
        let _ = std::io::stderr().flush();
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let tail: String = s
            .chars()
            .rev()
            .take(max - 1)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("…{tail}")
    }
}

fn run() -> std::result::Result<i32, Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Command::Compress {
            inputs,
            output,
            format,
            level,
            overwrite,
            password,
            split_mb,
        } => {
            let format = match format {
                Some(f) => f.into(),
                None => Format::from_path(&output).ok_or_else(|| {
                    format!(
                        "cannot infer format from '{}' — use .zip, .tar.zst, .tar.gz or --format",
                        output.display()
                    )
                })?,
            };
            let printer = progress_printer();
            let report = compress(
                &inputs,
                &output,
                &CompressOptions {
                    format,
                    level: level.into(),
                    overwrite,
                    password,
                    split_bytes: split_mb.map(|mb| mb * 1024 * 1024),
                },
                Some(&printer),
                &CancelToken::new(),
            )?;
            eprintln!();
            println!(
                "✓ {} — {} files, {} → {} ({:.1}% of original) in {:.2}s",
                report.output_path,
                report.files,
                human_bytes(report.bytes_in),
                human_bytes(report.bytes_out),
                report.ratio_percent.unwrap_or(100.0),
                report.elapsed_ms as f64 / 1000.0
            );
            Ok(0)
        }
        Command::Extract {
            archive,
            dest,
            overwrite,
            max_size_mb,
            password,
        } => {
            let printer = progress_printer();
            let report = extract(
                &archive,
                &dest,
                &ExtractOptions {
                    overwrite,
                    max_total_bytes: max_size_mb
                        .map(|mb| mb * 1024 * 1024)
                        .unwrap_or(DEFAULT_MAX_EXTRACT_BYTES),
                    password,
                    ..Default::default()
                },
                Some(&printer),
                &CancelToken::new(),
            )?;
            eprintln!();
            for warning in &report.warnings {
                eprintln!("⚠ {warning}");
            }
            if report.skipped_links > 0 {
                eprintln!(
                    "⚠ skipped {} symlink/hardlink entries (never created from archives)",
                    report.skipped_links
                );
            }
            println!(
                "✓ extracted {} files ({}) to {} in {:.2}s",
                report.files,
                human_bytes(report.bytes_out),
                report.output_path,
                report.elapsed_ms as f64 / 1000.0
            );
            Ok(0)
        }
        Command::List { archive, password } => {
            use std::fmt::Write as _;
            let info = list_with_password(&archive, password.as_deref())?;
            for warning in &info.warnings {
                eprintln!("⚠ {warning}");
            }
            let mut out = String::new();
            let _ = writeln!(
                out,
                "{}  [{}]  archive {}  →  {} uncompressed",
                info.path,
                info.format.label(),
                human_bytes(info.archive_size),
                human_bytes(info.total_size)
            );
            let _ = writeln!(out, "{:>12}  {:>12}  NAME", "SIZE", "PACKED");
            for entry in &info.entries {
                let _ = writeln!(
                    out,
                    "{:>12}  {:>12}  {}",
                    human_bytes(entry.size),
                    entry
                        .compressed_size
                        .map(human_bytes)
                        .unwrap_or_else(|| "—".to_string()),
                    entry.name
                );
            }
            let _ = writeln!(
                out,
                "{} entries, {} total",
                info.entries.len(),
                human_bytes(info.total_size)
            );
            // Ignore broken-pipe errors (e.g. `boltarc list x.zip | head`).
            let _ = std::io::stdout().write_all(out.as_bytes());
            Ok(0)
        }
        Command::Test { archive, password } => {
            let report = test_with_password(&archive, password.as_deref())?;
            if report.ok {
                println!(
                    "✓ OK — {} files, {} verified",
                    report.entries,
                    human_bytes(report.bytes_checked)
                );
                Ok(0)
            } else {
                eprintln!(
                    "✗ CORRUPT — {}",
                    report.error.unwrap_or_else(|| "unknown error".into())
                );
                Ok(1)
            }
        }
        Command::Search { folder, query } => {
            let result = search_archives(&folder, &query)?;
            for hit in &result.hits {
                println!(
                    "{:>12}  {}  in {}",
                    human_bytes(hit.size),
                    hit.entry,
                    hit.archive
                );
            }
            eprintln!(
                "{} match(es) · {} archives indexed · {} entries · {} skipped",
                result.hits.len(),
                result.archives_indexed,
                result.entries_indexed,
                result.skipped
            );
            Ok(0)
        }
        Command::Sha256 { file } => {
            println!("{}  {}", sha256_file(&file)?, file.display());
            Ok(0)
        }
        Command::Bench { inputs } => {
            let tmp = std::env::temp_dir().join(format!("boltarc-bench-{}", std::process::id()));
            std::fs::create_dir_all(&tmp)?;
            println!("Benchmarking your files (archives are deleted afterwards)…\n");
            println!(
                "{:<22} {:>10} {:>12} {:>12}",
                "FORMAT / LEVEL", "TIME", "SIZE", "RATIO"
            );
            for (format, level, label) in [
                (Format::Zip, Level::Fast, "ZIP / Fast"),
                (Format::Zip, Level::Balanced, "ZIP / Balanced"),
                (Format::Zip, Level::Max, "ZIP / Max"),
                (Format::TarZst, Level::Fast, "TAR.ZST / Fast"),
                (Format::TarZst, Level::Balanced, "TAR.ZST / Balanced"),
                (Format::TarZst, Level::Max, "TAR.ZST / Max"),
                (Format::TarGz, Level::Balanced, "TAR.GZ / Balanced"),
                (Format::SevenZip, Level::Balanced, "7Z / Balanced"),
                (Format::SevenZip, Level::Max, "7Z / Max"),
            ] {
                let out = tmp.join(format!("bench.{}", format.extension()));
                let report = compress(
                    &inputs,
                    &out,
                    &CompressOptions {
                        format,
                        level,
                        overwrite: true,
                        ..Default::default()
                    },
                    None,
                    &CancelToken::new(),
                )?;
                println!(
                    "{:<22} {:>8.2}s {:>12} {:>11.1}%",
                    label,
                    report.elapsed_ms as f64 / 1000.0,
                    human_bytes(report.bytes_out),
                    report.ratio_percent.unwrap_or(100.0)
                );
                let _ = std::fs::remove_file(&out);
            }
            let _ = std::fs::remove_dir(&tmp);
            Ok(0)
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("\n✗ {e}");
            ExitCode::from(1)
        }
    }
}
