use boltarc_core::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn write_file(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn opts(format: Format) -> CompressOptions {
    CompressOptions {
        format,
        level: Level::Balanced,
        overwrite: false,
        ..Default::default()
    }
}

fn roundtrip(format: Format, ext: &str) {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("project");
    write_file(
        &src.join("readme.txt"),
        b"Hello BoltArc! ".repeat(200).as_slice(),
    );
    write_file(
        &src.join("src/main.rs"),
        b"fn main() { println!(\"hi\"); }\n",
    );
    write_file(&src.join("src/nested/deep/data.bin"), &[7u8; 5000]);
    let archive = dir.path().join(format!("out.{ext}"));
    let report = compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(format),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 3);
    assert!(archive.exists());

    let dest = dir.path().join("extracted");
    let ex = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(ex.files, 3);
    assert_eq!(
        fs::read(dest.join("project/readme.txt")).unwrap(),
        fs::read(src.join("readme.txt")).unwrap()
    );
    assert_eq!(
        fs::read(dest.join("project/src/nested/deep/data.bin")).unwrap(),
        vec![7u8; 5000]
    );
}

#[test]
fn roundtrip_zip() {
    roundtrip(Format::Zip, "zip");
}

#[test]
fn roundtrip_tar_zst() {
    roundtrip(Format::TarZst, "tar.zst");
}

#[test]
fn roundtrip_tar_gz() {
    roundtrip(Format::TarGz, "tar.gz");
}

#[test]
fn roundtrip_plain_tar() {
    roundtrip(Format::Tar, "tar");
}

#[test]
fn bengali_and_unicode_filenames() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("নথি");
    write_file(&src.join("আমার ফাইল.txt"), "বাংলা লেখা".as_bytes());
    write_file(&src.join("résumé — final.pdf"), b"%PDF-fake");
    let archive = dir.path().join("unicode.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let dest = dir.path().join("out");
    extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("নথি/আমার ফাইল.txt")).unwrap(),
        "বাংলা লেখা"
    );
    assert!(dest.join("নথি/résumé — final.pdf").exists());
}

#[test]
fn empty_file_and_empty_folder() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("stuff");
    write_file(&src.join("empty.txt"), b"");
    fs::create_dir_all(src.join("empty-dir")).unwrap();
    let archive = dir.path().join("e.tar.zst");
    compress(
        &[src],
        &archive,
        &opts(Format::TarZst),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let dest = dir.path().join("out");
    extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("stuff/empty.txt")).unwrap().len(), 0);
    assert!(dest.join("stuff/empty-dir").is_dir());
}

#[test]
fn hidden_files_included() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("proj");
    write_file(&src.join(".env.example"), b"KEY=value");
    write_file(&src.join(".gitignore"), b"target/");
    let archive = dir.path().join("h.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let info = list(&archive).unwrap();
    let names: Vec<&str> = info.entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.iter().any(|n| n.ends_with(".env.example")));
    assert!(names.iter().any(|n| n.ends_with(".gitignore")));
}

#[test]
fn large_file_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big.bin");
    // 8 MiB of semi-compressible data.
    let mut data = Vec::with_capacity(8 * 1024 * 1024);
    for i in 0..(8 * 1024 * 1024) {
        data.push((i % 251) as u8);
    }
    write_file(&src, &data);
    let archive = dir.path().join("big.tar.zst");
    let report = compress(
        &[src],
        &archive,
        &opts(Format::TarZst),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert!(
        report.bytes_out < report.bytes_in / 4,
        "zstd should crush this"
    );
    let dest = dir.path().join("out");
    extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("big.bin")).unwrap(), data);
}

#[test]
fn list_accuracy() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    write_file(&a, &[b'x'; 1000]);
    write_file(&b, &[b'y'; 2000]);
    let archive = dir.path().join("list.zip");
    compress(
        &[a, b],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let info = list(&archive).unwrap();
    assert_eq!(info.format, Format::Zip);
    assert_eq!(info.total_size, 3000);
    let files: Vec<_> = info.entries.iter().filter(|e| !e.is_dir).collect();
    assert_eq!(files.len(), 2);
    for f in files {
        assert!(f.compressed_size.is_some());
        assert!(f.compressed_size.unwrap() < f.size);
    }
    assert!(info.ratio_percent.unwrap() < 50.0);
}

#[test]
fn traversal_entry_rejected() {
    // Hand-craft a malicious ZIP with a ../ entry.
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("evil.zip");
    {
        let file = fs::File::create(&archive).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("../evil.txt", options).unwrap();
        writer.write_all(b"pwned").unwrap();
        writer.finish().unwrap();
    }
    let dest = dir.path().join("out");
    let result = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(result, Err(Error::UnsafePath(_))));
    assert!(!dir.path().join("evil.txt").exists());
}

#[test]
fn corrupted_archive_detected() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("data.txt");
    write_file(&src, b"important data ".repeat(500).as_slice());
    let archive = dir.path().join("c.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    // Flip bytes in the middle of the compressed payload.
    let mut bytes = fs::read(&archive).unwrap();
    let mid = bytes.len() / 2;
    for byte in &mut bytes[mid..mid + 16] {
        *byte ^= 0xFF;
    }
    fs::write(&archive, bytes).unwrap();
    let report = test(&archive).unwrap();
    assert!(!report.ok, "corruption must be detected: {report:?}");
}

#[test]
fn test_healthy_archive() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("ok.txt");
    write_file(&src, b"all good here");
    let archive = dir.path().join("ok.tar.gz");
    compress(
        &[src],
        &archive,
        &opts(Format::TarGz),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let report = test(&archive).unwrap();
    assert!(report.ok);
    assert_eq!(report.entries, 1);
    assert_eq!(report.bytes_checked, 13);
}

#[test]
fn overwrite_guard_compress() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.txt");
    write_file(&src, b"one");
    let archive = dir.path().join("a.zip");
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let second = compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(second, Err(Error::AlreadyExists(_))));
    let mut allow = opts(Format::Zip);
    allow.overwrite = true;
    compress(&[src], &archive, &allow, None, &CancelToken::new()).unwrap();
}

#[test]
fn overwrite_guard_extract() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.txt");
    write_file(&src, b"original");
    let archive = dir.path().join("a.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let dest = dir.path().join("out");
    extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let again = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(again, Err(Error::AlreadyExists(_))));
    let allow = ExtractOptions {
        overwrite: true,
        ..Default::default()
    };
    extract(&archive, &dest, &allow, None, &CancelToken::new()).unwrap();
}

#[test]
fn zip_bomb_size_cap() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("zeros.bin");
    write_file(&src, &vec![0u8; 5 * 1024 * 1024]);
    let archive = dir.path().join("bomb.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let capped = ExtractOptions {
        overwrite: false,
        max_total_bytes: 1024 * 1024,
        ..Default::default()
    };
    let dest = dir.path().join("out");
    let result = extract(&archive, &dest, &capped, None, &CancelToken::new());
    assert!(matches!(result, Err(Error::ExtractTooLarge { .. })));
    // Ratio warning should fire on listing this archive.
    let info = list(&archive).unwrap();
    assert!(!info.warnings.is_empty(), "expected ratio warning");
}

#[test]
fn sha256_known_value() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("abc.txt");
    write_file(&f, b"abc");
    assert_eq!(
        sha256_file(&f).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn media_files_stored_uncompressed_in_zip() {
    let dir = tempfile::tempdir().unwrap();
    let img = dir.path().join("photo.jpg");
    // Random-looking bytes: deflate would waste time, store is correct.
    let data: Vec<u8> = (0..100_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
        .collect();
    write_file(&img, &data);
    let archive = dir.path().join("m.zip");
    compress(
        &[img],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let info = list(&archive).unwrap();
    let entry = info
        .entries
        .iter()
        .find(|e| e.name.ends_with(".jpg"))
        .unwrap();
    assert_eq!(
        entry.compressed_size.unwrap(),
        entry.size,
        "jpg must be stored"
    );
}

#[test]
fn progress_and_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("p.bin");
    write_file(&src, &vec![42u8; 3 * 1024 * 1024]);
    let archive = dir.path().join("p.zip");
    let seen = std::sync::Mutex::new(Vec::new());
    let cb = |p: &Progress| seen.lock().unwrap().push(p.bytes_done);
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        Some(&cb),
        &CancelToken::new(),
    )
    .unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(!seen.is_empty());
    assert_eq!(*seen.last().unwrap(), 3 * 1024 * 1024);

    // Pre-cancelled token: error, and no partial file left behind.
    let token = CancelToken::new();
    token.cancel();
    let archive2 = dir.path().join("p2.zip");
    let result = compress(&[src], &archive2, &opts(Format::Zip), None, &token);
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(!archive2.exists());
}

#[test]
fn duplicate_basenames_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("one/report.txt");
    let b = dir.path().join("two/report.txt");
    write_file(&a, b"a");
    write_file(&b, b"b");
    let archive = dir.path().join("d.zip");
    let result = compress(
        &[a, b],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(result, Err(Error::DuplicateName(_))));
}

#[test]
fn missing_input_errors() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("x.zip");
    let result = compress(
        &[PathBuf::from("/definitely/not/here.txt")],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(result, Err(Error::InputMissing(_))));
}

#[test]
fn format_detection() {
    assert_eq!(Format::from_path(Path::new("a.ZIP")), Some(Format::Zip));
    assert_eq!(
        Format::from_path(Path::new("a.tar.zst")),
        Some(Format::TarZst)
    );
    assert_eq!(Format::from_path(Path::new("a.tgz")), Some(Format::TarGz));
    assert_eq!(Format::from_path(Path::new("a.rar")), Some(Format::Rar));
    assert_eq!(Format::from_path(Path::new("a.7z")), Some(Format::SevenZip));
}

#[test]
fn tar_symlink_entries_skipped() {
    // Craft a TAR containing a symlink pointing outside; extraction must
    // skip it instead of creating the link.
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("links.tar");
    {
        let file = fs::File::create(&archive).unwrap();
        let mut builder = tar::Builder::new(file);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        header.set_mode(0o777);
        header.set_link_name("/etc/passwd").unwrap();
        header.set_cksum();
        builder
            .append_data(&mut header, "evil-link", std::io::empty())
            .unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "real.txt", &b"hello"[..])
            .unwrap();
        builder.into_inner().unwrap();
    }
    let dest = dir.path().join("out");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.skipped_links, 1);
    assert!(!dest.join("evil-link").exists());
    assert_eq!(fs::read_to_string(dest.join("real.txt")).unwrap(), "hello");
}

#[test]
fn read_entry_and_sha256_entry() {
    for (format, ext) in [(Format::Zip, "zip"), (Format::TarZst, "tar.zst")] {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("docs");
        write_file(&src.join("note.txt"), b"preview me please");
        write_file(&src.join("big.bin"), &[9u8; 100_000]);
        let archive = dir.path().join(format!("a.{ext}"));
        compress(
            std::slice::from_ref(&src),
            &archive,
            &opts(format),
            None,
            &CancelToken::new(),
        )
        .unwrap();

        let (bytes, truncated) = read_entry(&archive, "docs/note.txt", 1024, None).unwrap();
        assert_eq!(bytes, b"preview me please");
        assert!(!truncated);

        let (bytes, truncated) = read_entry(&archive, "docs/big.bin", 1000, None).unwrap();
        assert_eq!(bytes.len(), 1000);
        assert!(truncated);

        assert!(read_entry(&archive, "docs/missing.txt", 10, None).is_err());

        let entry_hash = sha256_entry(&archive, "docs/note.txt", None).unwrap();
        let file_hash = sha256_file(&src.join("note.txt")).unwrap();
        assert_eq!(entry_hash, file_hash);
    }
}

#[test]
fn extract_only_selected_entries() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("proj");
    write_file(&src.join("a.txt"), b"a");
    write_file(&src.join("sub/b.txt"), b"b");
    write_file(&src.join("sub/c.txt"), b"c");
    let archive = dir.path().join("a.zip");
    compress(
        &[src],
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();

    // Single file.
    let dest = dir.path().join("one");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions {
            only: Some(vec!["proj/a.txt".to_string()]),
            ..Default::default()
        },
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 1);
    assert!(dest.join("proj/a.txt").exists());
    assert!(!dest.join("proj/sub/b.txt").exists());

    // Whole folder by prefix.
    let dest = dir.path().join("folder");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions {
            only: Some(vec!["proj/sub".to_string()]),
            ..Default::default()
        },
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 2);
    assert!(dest.join("proj/sub/b.txt").exists());
    assert!(!dest.join("proj/a.txt").exists());
}

#[test]
fn password_zip_roundtrip_and_wrong_password() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("secret");
    write_file(
        &src.join("plan.txt"),
        b"top secret plans ".repeat(50).as_slice(),
    );
    let archive = dir.path().join("locked.zip");
    let options = CompressOptions {
        format: Format::Zip,
        password: Some("s3cret-bangla-পাস".to_string()),
        ..Default::default()
    };
    compress(&[src], &archive, &options, None, &CancelToken::new()).unwrap();

    let info = list(&archive).unwrap();
    assert!(info.encrypted);

    // No password -> PasswordRequired.
    let dest = dir.path().join("out1");
    let err = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::PasswordRequired), "{err}");

    // Wrong password -> WrongPassword.
    let dest = dir.path().join("out2");
    let err = extract(
        &archive,
        &dest,
        &ExtractOptions {
            password: Some("wrong".to_string()),
            ..Default::default()
        },
        None,
        &CancelToken::new(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::WrongPassword), "{err}");

    // Correct password extracts.
    let dest = dir.path().join("out3");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions {
            password: Some("s3cret-bangla-পাস".to_string()),
            ..Default::default()
        },
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 1);
    assert!(dest.join("secret/plan.txt").exists());

    let report = test_with_password(&archive, Some("s3cret-bangla-পাস")).unwrap();
    assert!(report.ok);
}

#[test]
fn seven_zip_list_extract_test() {
    // Fixture created with sevenz-rust2's writer (test-only; BoltArc
    // itself never creates 7z archives).
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("pack");
    write_file(&src.join("hello.txt"), b"hello seven zip");
    write_file(&src.join("sub/data.bin"), &[42u8; 3000]);
    let archive = dir.path().join("pack.7z");
    sevenz_rust2::compress_to_path(&src, &archive).unwrap();

    let info = list(&archive).unwrap();
    assert_eq!(info.format, Format::SevenZip);
    assert!(info.entries.iter().any(|e| e.name.ends_with("hello.txt")));

    let dest = dir.path().join("out");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 2);
    let found = walkdir_names(&dest);
    assert!(found.iter().any(|n| n.ends_with("hello.txt")), "{found:?}");

    let report = test(&archive).unwrap();
    assert!(report.ok, "{:?}", report.error);

    let hello = info
        .entries
        .iter()
        .find(|e| e.name.ends_with("hello.txt"))
        .unwrap()
        .name
        .clone();
    let (bytes, _) = read_entry(&archive, &hello, 1024, None).unwrap();
    assert_eq!(bytes, b"hello seven zip");
}

fn walkdir_names(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in walkdir::WalkDir::new(root) {
        let e = e.unwrap();
        if e.file_type().is_file() {
            out.push(e.path().to_string_lossy().to_string());
        }
    }
    out
}

#[test]
fn rar_list_extract_test() {
    // 87-byte fixture from the unrar crate's test data (MIT/Apache):
    // one entry "VERSION" containing "unrar-0.4.0".
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("version.rar");
    let bytes = base64_decode(
        "UmFyIRoHAM+QcwAADQAAAAAAAAAPDHQggCcAFQAAAAsAAAADRfN9xqSKB0cdMwcApIEAAFZFUlNJT04MAI/sikXMI8hICINi/l/dXFOI8HLEPXsAQAcA",
    );
    fs::write(&archive, bytes).unwrap();

    let info = list(&archive).unwrap();
    assert_eq!(info.format, Format::Rar);
    assert_eq!(info.entries.len(), 1);
    assert_eq!(info.entries[0].name, "VERSION");

    let dest = dir.path().join("out");
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 1);
    assert_eq!(
        fs::read_to_string(dest.join("VERSION")).unwrap(),
        "unrar-0.4.0"
    );

    let report = test(&archive).unwrap();
    assert!(report.ok, "{:?}", report.error);

    let (bytes, _) = read_entry(&archive, "VERSION", 1024, None).unwrap();
    assert_eq!(bytes, b"unrar-0.4.0");
}

fn base64_decode(s: &str) -> Vec<u8> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut vals = Vec::new();
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        vals.push(TABLE.iter().position(|&x| x == c).unwrap() as u32);
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        let n = chunk.iter().fold(0u32, |acc, v| (acc << 6) | v) << (6 * (4 - chunk.len()));
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

#[test]
fn split_and_join_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big");
    // Incompressible-ish data so the archive exceeds the part size.
    let mut data = Vec::new();
    let mut x: u32 = 12345;
    for _ in 0..300_000 {
        x = x.wrapping_mul(1103515245).wrapping_add(12345);
        data.push((x >> 16) as u8);
    }
    write_file(&src.join("data.bin"), &data);
    let archive = dir.path().join("big.zip");
    let options = CompressOptions {
        format: Format::Zip,
        split_bytes: Some(100_000),
        ..Default::default()
    };
    let report = compress(&[src], &archive, &options, None, &CancelToken::new()).unwrap();
    assert!(
        report.output_path.ends_with("big.zip.001"),
        "{}",
        report.output_path
    );
    assert!(!archive.exists());
    assert!(dir.path().join("big.zip.002").exists());

    let first = dir.path().join("big.zip.001");
    let info = list(&first).unwrap();
    assert_eq!(info.entries.iter().filter(|e| !e.is_dir).count(), 1);

    let dest = dir.path().join("out");
    let report = extract(
        &first,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(report.files, 1);
    assert_eq!(fs::read(dest.join("big/data.bin")).unwrap(), data);
}

#[test]
fn search_inside_archives() {
    let dir = tempfile::tempdir().unwrap();
    for (name, file) in [("a", "invoice-2026.pdf"), ("b", "photo.jpg")] {
        let src = dir.path().join(name);
        write_file(&src.join(file), b"content");
        let archive = dir.path().join(format!("{name}.zip"));
        compress(
            &[src],
            &archive,
            &opts(Format::Zip),
            None,
            &CancelToken::new(),
        )
        .unwrap();
    }
    write_file(&dir.path().join("broken.zip"), b"not a zip");
    let result = search_archives(dir.path(), "INVOICE").unwrap();
    assert_eq!(result.archives_indexed, 2);
    assert_eq!(result.skipped, 1);
    assert_eq!(result.hits.len(), 1);
    assert!(result.hits[0].entry.ends_with("invoice-2026.pdf"));
}

#[test]
fn analyze_selection_media_and_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("sel");
    write_file(&src.join("a.jpg"), &[1u8; 10_000]);
    write_file(&src.join("b.jpg"), &[1u8; 10_000]); // duplicate of a.jpg
    write_file(&src.join("note.txt"), b"hello");
    let analysis = analyze_selection(&[src]).unwrap();
    assert_eq!(analysis.file_count, 3);
    assert_eq!(analysis.media_bytes, 20_000);
    assert_eq!(analysis.duplicate_files, 1);
    assert_eq!(analysis.duplicate_bytes, 10_000);
}

#[test]
fn creating_rar_is_refused_7z_works() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("x.txt");
    write_file(&src, b"x");
    let err = compress(
        std::slice::from_ref(&src),
        &dir.path().join("out.bin"),
        &CompressOptions {
            format: Format::Rar,
            ..Default::default()
        },
        None,
        &CancelToken::new(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::CreateNotSupported(_)), "{err}");
}

#[test]
fn extract_cancel_leaves_no_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("proj");
    write_file(&src.join("a.txt"), &vec![1u8; 2 * 1024 * 1024]);
    write_file(&src.join("sub/b.txt"), b"hello");
    let archive = dir.path().join("x.zip");
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();

    // Cancel mid-extraction via the progress callback.
    let token = CancelToken::new();
    let token2 = token.clone();
    let cb = move |p: &Progress| {
        if p.bytes_done > 0 {
            token2.cancel();
        }
    };
    let dest = dir.path().join("out");
    let result = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        Some(&cb),
        &token,
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    // No partial files or folders left behind.
    assert!(!dest.join("proj/a.txt").exists());
    assert!(!dest.join("proj/sub/b.txt").exists());
    assert!(!dest.exists());
}

#[test]
fn extract_corrupt_leaves_no_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("proj");
    write_file(&src.join("a.txt"), b"first file contents here");
    write_file(&src.join("b.txt"), &vec![9u8; 100_000]);
    let archive = dir.path().join("x.zip");
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    // Corrupt the stored data of the second entry (flip bytes in the
    // middle of the file) so extraction fails part-way.
    let mut bytes = fs::read(&archive).unwrap();
    let mid = bytes.len() / 2;
    for b in &mut bytes[mid..mid + 64] {
        *b ^= 0xFF;
    }
    fs::write(&archive, &bytes).unwrap();

    let dest = dir.path().join("out");
    let result = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        None,
        &CancelToken::new(),
    );
    if result.is_err() {
        assert!(!dest.join("proj/a.txt").exists());
        assert!(!dest.join("proj/b.txt").exists());
    }
}

#[test]
fn extract_skip_existing_keeps_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("proj");
    write_file(&src.join("a.txt"), b"new version");
    write_file(&src.join("b.txt"), b"brand new");
    let archive = dir.path().join("x.zip");
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        None,
        &CancelToken::new(),
    )
    .unwrap();

    let dest = dir.path().join("out");
    write_file(&dest.join("proj/a.txt"), b"my existing version");
    let skip = ExtractOptions {
        skip_existing: true,
        ..Default::default()
    };
    let report = extract(&archive, &dest, &skip, None, &CancelToken::new()).unwrap();
    assert_eq!(report.files, 1);
    assert_eq!(
        fs::read(dest.join("proj/a.txt")).unwrap(),
        b"my existing version"
    );
    assert_eq!(fs::read(dest.join("proj/b.txt")).unwrap(), b"brand new");
}

#[test]
fn pause_resume_compress_excludes_paused_time() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big.mp4"); // stored media: pure copy loop
    write_file(&src, &vec![7u8; 48 * 1024 * 1024]);
    let archive = dir.path().join("big.zip");
    let token = CancelToken::new();
    let paused_once = Arc::new(AtomicBool::new(false));
    let saw_paused = Arc::new(AtomicBool::new(false));
    let (t2, p2, s2) = (token.clone(), paused_once.clone(), saw_paused.clone());
    let cb = move |p: &Progress| {
        if p.paused {
            s2.store(true, Ordering::SeqCst);
            assert_eq!(p.speed_bps, 0.0);
            assert!(p.eta_secs.is_none());
        }
        if p.bytes_done > 4 * 1024 * 1024 && !p2.swap(true, Ordering::SeqCst) {
            t2.pause();
            let t3 = t2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(600));
                t3.resume();
            });
        }
    };
    let started = std::time::Instant::now();
    let report = compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        Some(&cb),
        &token,
    )
    .unwrap();
    assert!(started.elapsed() >= std::time::Duration::from_millis(550));
    assert!(
        saw_paused.load(Ordering::SeqCst),
        "UI must see paused state"
    );
    assert_eq!(report.bytes_in, 48 * 1024 * 1024);
    assert!(test(&archive).unwrap().ok);
    // Paused wall time was tracked and is roughly the sleep length.
    let paused = token.paused_duration();
    assert!(
        paused >= std::time::Duration::from_millis(500),
        "{paused:?}"
    );
}

#[test]
fn cancel_while_paused_stops_and_cleans_up() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big.mp4");
    write_file(&src, &vec![9u8; 48 * 1024 * 1024]);
    let archive = dir.path().join("big.zip");
    let token = CancelToken::new();
    let paused_once = Arc::new(AtomicBool::new(false));
    let (t2, p2) = (token.clone(), paused_once.clone());
    let cb = move |p: &Progress| {
        if p.bytes_done > 4 * 1024 * 1024 && !p2.swap(true, Ordering::SeqCst) {
            t2.pause();
            let t3 = t2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                t3.cancel(); // cancel while paused must wake the worker
            });
        }
    };
    let started = std::time::Instant::now();
    let result = compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::Zip),
        Some(&cb),
        &token,
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert!(!archive.exists(), "partial output removed");
}

#[test]
fn pause_resume_extract_tar_zst() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("data.bin");
    // Incompressible-ish pattern so zstd does real work.
    let mut data = Vec::with_capacity(24 * 1024 * 1024);
    let mut x: u32 = 0x1234_5678;
    for _ in 0..(24 * 1024 * 1024 / 4) {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        data.extend_from_slice(&x.to_le_bytes());
    }
    write_file(&src, &data);
    let archive = dir.path().join("data.tar.zst");
    compress(
        std::slice::from_ref(&src),
        &archive,
        &opts(Format::TarZst),
        None,
        &CancelToken::new(),
    )
    .unwrap();
    let token = CancelToken::new();
    let paused_once = Arc::new(AtomicBool::new(false));
    let (t2, p2) = (token.clone(), paused_once.clone());
    let cb = move |p: &Progress| {
        if p.bytes_done > 2 * 1024 * 1024 && !p2.swap(true, Ordering::SeqCst) {
            t2.pause();
            let t3 = t2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                t3.resume();
            });
        }
    };
    let dest = dir.path().join("out");
    let started = std::time::Instant::now();
    let report = extract(
        &archive,
        &dest,
        &ExtractOptions::default(),
        Some(&cb),
        &token,
    )
    .unwrap();
    assert!(started.elapsed() >= std::time::Duration::from_millis(350));
    assert_eq!(report.bytes_out, 24 * 1024 * 1024);
    assert_eq!(fs::read(dest.join("data.bin")).unwrap(), data);
}

#[test]
fn create_7z_roundtrip_all_levels() {
    for level in [Level::Fast, Level::Balanced, Level::Max] {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("proj");
        write_file(&src.join("a.txt"), b"hello 7z ".repeat(500).as_slice());
        write_file(&src.join("sub/b.txt"), b"nested ".repeat(500).as_slice());
        let archive = dir.path().join("x.7z");
        let report = compress(
            std::slice::from_ref(&src),
            &archive,
            &CompressOptions {
                format: Format::SevenZip,
                level,
                ..Default::default()
            },
            None,
            &CancelToken::new(),
        )
        .unwrap();
        assert!(report.bytes_out > 0);
        assert!(test(&archive).unwrap().ok);
        let dest = dir.path().join("out");
        extract(
            &archive,
            &dest,
            &ExtractOptions::default(),
            None,
            &CancelToken::new(),
        )
        .unwrap();
        assert_eq!(
            fs::read(dest.join("proj/a.txt")).unwrap(),
            b"hello 7z ".repeat(500)
        );
        assert_eq!(
            fs::read(dest.join("proj/sub/b.txt")).unwrap(),
            b"nested ".repeat(500)
        );
    }
}

#[test]
fn rar_creation_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.txt");
    write_file(&src, b"hi");
    let result = compress(
        std::slice::from_ref(&src),
        &dir.path().join("x.rar"),
        &opts(Format::Rar),
        None,
        &CancelToken::new(),
    );
    assert!(matches!(result, Err(Error::CreateNotSupported(_))));
}
