use super::media::*;
use super::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn encodes_base64_with_padding() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(encode_base64(&[0xfb, 0xff, 0xfe]), "+//+");
}

#[test]
fn reads_preview_images_and_rejects_everything_else() {
    let dir = TempDir::new().expect("create temp dir");
    let png = dir.path().join("shot.png");
    let png_bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    fs::write(&png, png_bytes).expect("write png");
    let image = read_preview_image(&png).expect("read png");
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.byte_len, png_bytes.len() as u64);
    assert_eq!(image.data_base64, encode_base64(png_bytes));

    let svg = dir.path().join("logo.svg");
    fs::write(
        &svg,
        "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    )
    .expect("write svg");
    assert_eq!(
        read_preview_image(&svg).expect("read svg").mime,
        "image/svg+xml"
    );

    // A secret renamed to .png is not an image and must never be returned.
    let fake = dir.path().join("id_rsa.png");
    fs::write(&fake, "-----BEGIN OPENSSH PRIVATE KEY-----").expect("write fake");
    let err = read_preview_image(&fake).expect_err("reject non-image");
    assert_eq!(err.code, DcErrorCode::InvalidInput);

    let err = read_preview_image(dir.path()).expect_err("reject directory");
    assert_eq!(err.code, DcErrorCode::InvalidPath);

    let err = read_preview_image(&dir.path().join("missing.png")).expect_err("missing");
    assert_eq!(err.code, DcErrorCode::NotFound);

    let big = dir.path().join("big.png");
    let file = fs::File::create(&big).expect("create big");
    file.set_len(MAX_PREVIEW_IMAGE_BYTES + 1).expect("grow big");
    let err = read_preview_image(&big).expect_err("reject oversized");
    assert_eq!(err.code, DcErrorCode::InvalidInput);
}

#[test]
fn recognizes_common_raster_image_extensions_and_magic_bytes() {
    for name in [
        "favicon.png",
        "HERO.WEBP",
        "photo.jpg",
        "photo.jpeg",
        "anim.gif",
        "sprite.bmp",
        "app.ico",
        "pointer.cur",
        "banner.avif",
        "scan.tif",
        "scan.tiff",
        "shot.heic",
        "shot.heif",
        "render.jxl",
        "frames.apng",
    ] {
        assert!(
            is_raster_image_path(Path::new(name)),
            "expected raster image: {name}"
        );
    }
    for non_raster in ["logo.svg", "index.ts", "main.rs", "README.md", "Makefile"] {
        assert!(
            !is_raster_image_path(Path::new(non_raster)),
            "expected non-raster: {non_raster}"
        );
    }

    let dir = TempDir::new().expect("create temp dir");
    let cases: &[(&str, &[u8], &str)] = &[
        ("a.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10], "image/jpeg"),
        ("a.gif", b"GIF89a\x01\x00\x01\x00", "image/gif"),
        ("a.webp", b"RIFF\x12\x00\x00\x00WEBPVP8 ", "image/webp"),
        (
            "a.bmp",
            &[
                b'B', b'M', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            "image/bmp",
        ),
        (
            "a.ico",
            &[0x00, 0x00, 0x01, 0x00, 0x01, 0x00],
            "image/x-icon",
        ),
        (
            "a.cur",
            &[0x00, 0x00, 0x02, 0x00, 0x01, 0x00],
            "image/x-icon",
        ),
        ("a.tif", &[0x49, 0x49, 0x2A, 0x00, 0x08, 0x00], "image/tiff"),
        (
            "a.tiff",
            &[0x4D, 0x4D, 0x00, 0x2A, 0x00, 0x08],
            "image/tiff",
        ),
        (
            "a.avif",
            b"\x00\x00\x00\x14ftypavif\x00\x00\x00\x00mif1",
            "image/avif",
        ),
        (
            "mif_avif.avif",
            b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00mif1avif",
            "image/avif",
        ),
        (
            "a.heic",
            b"\x00\x00\x00\x14ftypheic\x00\x00\x00\x00mif1",
            "image/heic",
        ),
        (
            "mif_heic.heic",
            b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00mif1heic",
            "image/heic",
        ),
        (
            "a.heif",
            b"\x00\x00\x00\x14ftypmif1\x00\x00\x00\x00miaf",
            "image/heif",
        ),
        (
            "a.jxl",
            &[
                0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
            ],
            "image/jxl",
        ),
        ("naked.jxl", &[0xFF, 0x0A, 0x00, 0x00], "image/jxl"),
    ];

    for (file_name, bytes, expected_mime) in cases {
        let path = dir.path().join(file_name);
        fs::write(&path, bytes).expect("write image sample");
        let loaded = read_image_file(&path).expect("read_image_file");
        assert_eq!(loaded.mime, *expected_mime, "file {file_name}");
        assert_eq!(loaded.byte_len, bytes.len() as u64);
    }

    let oversized = dir.path().join("huge.png");
    let file = fs::File::create(&oversized).expect("create huge");
    file.set_len(MAX_IMAGE_VIEWER_BYTES + 1).expect("grow huge");
    let err = read_image_file(&oversized).expect_err("reject oversized viewer image");
    assert_eq!(err.code, DcErrorCode::InvalidInput);
}

#[test]
fn lists_directories_before_files_sorted_alphabetically() {
    let dir = TempDir::new().expect("create temp dir");
    fs::create_dir(dir.path().join("zeta")).expect("create zeta");
    fs::create_dir(dir.path().join("alpha")).expect("create alpha");
    fs::write(dir.path().join("b.txt"), "hello").expect("write b.txt");
    fs::write(dir.path().join("A.txt"), "world").expect("write A.txt");

    let entries = read_directory(dir.path()).expect("read directory");
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "zeta", "A.txt", "b.txt"]);
    assert!(entries[0].is_dir);
    assert!(!entries[2].is_dir);
}

#[test]
fn truncates_large_preview_and_detects_binary() {
    let dir = TempDir::new().expect("create temp dir");
    let text_path = dir.path().join("sample.txt");
    fs::write(&text_path, "abcdefghij").expect("write text");

    let preview = read_text_preview(&text_path, Some(4)).expect("read preview");
    assert_eq!(preview.content, "abcd");
    assert!(preview.truncated);
    assert!(!preview.is_binary);
    assert_eq!(preview.byte_len, 10);

    let bin_path = dir.path().join("sample.bin");
    fs::write(&bin_path, [0_u8, 1, 2, 3]).expect("write bin");
    let bin_preview = read_text_preview(&bin_path, None).expect("read bin");
    assert!(bin_preview.is_binary);
    assert!(bin_preview.content.is_empty());
}

#[test]
fn atomic_json_write_and_read_roundtrip() {
    let dir = TempDir::new().expect("create temp dir");
    let target = dir.path().join("nested").join("config.json");
    let payload = serde_json::json!({ "zoom": 110, "compact": true });

    atomic_write_json(&target, &payload).expect("write json");
    let read_back: Option<serde_json::Value> = read_json_optional(&target).expect("read json");
    assert_eq!(read_back, Some(payload));

    let missing = dir.path().join("missing.json");
    let none_val: Option<serde_json::Value> = read_json_optional(&missing).expect("read missing");
    assert!(none_val.is_none());
}

#[test]
fn read_text_preview_trims_incomplete_utf8_multibyte_tail() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("utf8.txt");
    // "a€b" -> 'a' (1 byte), '€' (3 bytes: E2 82 AC), 'b' (1 byte)
    fs::write(&path, "a\u{20AC}b").expect("write utf8");

    let preview = read_text_preview(&path, Some(2)).expect("preview at 2 bytes");
    assert!(preview.truncated);
    assert_eq!(preview.content, "a");
    assert!(!preview.content.contains('\u{FFFD}'));

    let preview3 = read_text_preview(&path, Some(3)).expect("preview at 3 bytes");
    assert!(preview3.truncated);
    assert_eq!(preview3.content, "a");

    let preview4 = read_text_preview(&path, Some(4)).expect("preview at 4 bytes");
    assert!(preview4.truncated);
    assert_eq!(preview4.content, "a\u{20AC}");
}

#[test]
fn resolve_confined_path_rejects_traversal_drive_prefix_null_and_symlink_escape() {
    let root_dir = TempDir::new().expect("root dir");
    let outside_dir = TempDir::new().expect("outside dir");
    fs::write(outside_dir.path().join("secret.txt"), "top-secret").expect("write outside");

    assert!(resolve_confined_relative_path(root_dir.path(), Path::new("src/main.rs")).is_ok());
    assert!(resolve_confined_path(root_dir.path(), Path::new("../outside.txt")).is_err());
    assert!(resolve_confined_path(root_dir.path(), Path::new("a\0b.txt")).is_err());
    assert!(
        resolve_confined_relative_path(root_dir.path(), Path::new("C:\\Windows\\win.ini")).is_err()
    );
    assert!(resolve_confined_relative_path(root_dir.path(), Path::new("/etc/passwd")).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let escape_link = root_dir.path().join("escape");
        symlink(outside_dir.path(), &escape_link).expect("create symlink");
        // Multi-level non-existent path through symlink must be rejected.
        let err = resolve_confined_relative_path(
            root_dir.path(),
            Path::new("escape/new_dir/deep/evil.txt"),
        )
        .expect_err("must block symlink escape with missing parent dirs");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Dangling symlink must also be rejected.
        let dangling = root_dir.path().join("dangling");
        symlink(outside_dir.path().join("does-not-exist"), &dangling)
            .expect("create dangling symlink");
        assert!(resolve_confined_relative_path(root_dir.path(), Path::new("dangling")).is_err());
    }
}

#[cfg(unix)]
#[test]
fn atomic_write_preserves_unix_permissions_and_symlink_target() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = TempDir::new().expect("temp dir");
    let script = dir.path().join("run.sh");
    fs::write(&script, "#!/bin/sh\necho old\n").expect("write script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod 755");

    atomic_write_bytes(&script, b"#!/bin/sh\necho new\n").expect("atomic save");
    let mode = fs::metadata(&script).expect("meta").permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);

    let link = dir.path().join("run-link.sh");
    symlink(&script, &link).expect("create symlink");
    atomic_write_bytes(&link, b"#!/bin/sh\necho via-link\n").expect("atomic save symlink");
    assert!(
        fs::symlink_metadata(&link)
            .expect("lstat link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(&script).expect("read target"),
        "#!/bin/sh\necho via-link\n"
    );
}

#[test]
fn binary_extension_and_content_sniffing_blocks_media_and_blobs_but_allows_text_and_images() {
    for blocked in [
        "video.webm",
        "movie.MP4",
        "clip.mov",
        "archive.zip",
        "spec.pdf",
        "module.wasm",
        "store.sqlite",
        "audio.mp3",
        "installer.dmg",
    ] {
        assert!(
            is_unsupported_binary_path(Path::new(blocked)),
            "{blocked} should be recognized as unsupported binary"
        );
    }

    for allowed in [
        "favicon.png",
        "photo.webp",
        "icon.svg",
        "app.ts",
        "module.mts",
        "common.cts",
        "main.rs",
        "README.md",
        "styles.css",
    ] {
        assert!(
            !is_unsupported_binary_path(Path::new(allowed)),
            "{allowed} must NOT be blocked as unsupported binary"
        );
    }

    let dir = TempDir::new().expect("temp dir");

    let webm = dir.path().join("video.webm");
    fs::write(&webm, b"\x1a\x45\xdf\xa3mock-webm").expect("write webm");
    assert!(sniff_is_binary_file(&webm).expect("sniff webm"));

    let raw_bin = dir.path().join("compiled-tool");
    fs::write(&raw_bin, b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00").expect("write elf");
    assert!(sniff_is_binary_file(&raw_bin).expect("sniff elf"));

    let utf8_text = dir.path().join("notes.txt");
    fs::write(&utf8_text, "Hello, Dev Commander!\nUmlaute: ae oe ue\n").expect("write txt");
    assert!(!sniff_is_binary_file(&utf8_text).expect("sniff txt"));

    let utf16_text = dir.path().join("utf16-notes.txt");
    fs::write(&utf16_text, b"\xFF\xFEH\x00i\x00!\x00").expect("write utf16");
    assert!(!sniff_is_binary_file(&utf16_text).expect("sniff utf16"));

    let png = dir.path().join("preview.png");
    fs::write(&png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR").expect("write png");
    assert!(
        !sniff_is_binary_file(&png).expect("sniff png"),
        "raster images belong to the dedicated image viewer"
    );

    assert_eq!(format_byte_size(512), "512 B");
    assert_eq!(format_byte_size(2048), "2.0 KB");
    assert_eq!(format_byte_size(5 * 1024 * 1024), "5.0 MB");
}
