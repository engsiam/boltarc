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
    assert_eq!(Format::from_path(Path::new("a.rar")), None);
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
            &[src.clone()],
            &archive,
            &opts(format),
            None,
            &CancelToken::new(),
        )
        .unwrap();

        let (bytes, truncated) = read_entry(&archive, "docs/note.txt", 1024).unwrap();
        assert_eq!(bytes, b"preview me please");
        assert!(!truncated);

        let (bytes, truncated) = read_entry(&archive, "docs/big.bin", 1000).unwrap();
        assert_eq!(bytes.len(), 1000);
        assert!(truncated);

        assert!(read_entry(&archive, "docs/missing.txt", 10).is_err());

        let entry_hash = sha256_entry(&archive, "docs/note.txt").unwrap();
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
