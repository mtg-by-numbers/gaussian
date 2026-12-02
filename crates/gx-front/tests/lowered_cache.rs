//! Integrity sealing and atomic writes for the lowering caches
//! (`gx-front::lower::cache`). Needs no card data.

gx_alloc::install!();

use gx_front::lower::cache::{seal, unseal, write_atomic};
use std::path::{Path, PathBuf};
use std::sync::Barrier;

/// A clean scratch directory: Bazel's `TEST_TMPDIR`, else Cargo's per-target one.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(PathBuf::from))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let d = base.join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn has_tmp_file(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .expect("read scratch dir")
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().contains(".tmp-"))
}

#[test]
fn a_sealed_body_reads_back() {
    assert_eq!(unseal(&seal(b"a\nb\n")), Some(&b"a\nb\n"[..]));
    assert_eq!(unseal(&seal(b"")), Some(&b""[..]));
}

#[test]
fn a_body_missing_lines_is_refused() {
    let body: Vec<u8> = (0..10)
        .flat_map(|i| format!("line-{i}\n").into_bytes())
        .collect();
    let sealed = seal(&body);

    // Keep the header, drop every other body line.
    let header_end = sealed.iter().position(|&b| b == b'\n').expect("header nl") + 1;
    let mut half = sealed[..header_end].to_vec();
    for (idx, line) in sealed[header_end..]
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        if idx % 2 == 0 {
            half.extend_from_slice(line);
            half.push(b'\n');
        }
    }
    assert_eq!(unseal(&half), None);

    // Body cut mid-line.
    let cut = &sealed[..sealed.len() - 3];
    assert_eq!(unseal(cut), None);

    // Single byte changed inside the body (line count and trailing newline intact).
    let mut flipped = sealed.clone();
    flipped[header_end] ^= 1;
    assert_eq!(unseal(&flipped), None);
}

#[test]
fn a_file_without_the_header_is_refused() {
    assert_eq!(unseal(b"a\nb\n"), None);
    assert_eq!(unseal(b""), None);
}

#[test]
fn a_write_leaves_the_sealed_file_and_no_temporary() {
    let dir = scratch("cache-write-single");
    let path = dir.join("lowered-test.jsonl");
    let body = b"alpha\nbeta\ngamma\n";
    write_atomic(&path, &seal(body));

    let raw = std::fs::read(&path).expect("read written cache");
    assert_eq!(unseal(&raw), Some(&body[..]));
    assert!(!has_tmp_file(&dir), "leftover .tmp- file in {dir:?}");
}

#[test]
fn eight_writers_of_one_path_leave_a_whole_file() {
    let dir = scratch("cache-write-concurrent");
    let path = dir.join("lowered-concurrent.jsonl");
    let body: Vec<u8> = (0..2_000)
        .flat_map(|i| format!("{{\"id\":\"card-{i:04}\"}}\n").into_bytes())
        .collect();
    let sealed = seal(&body);
    let barrier = Barrier::new(8);

    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                barrier.wait();
                write_atomic(&path, &sealed);
            });
        }
    });

    let raw = std::fs::read(&path).expect("read concurrently written cache");
    assert_eq!(unseal(&raw), Some(&body[..]));
    assert!(!has_tmp_file(&dir), "leftover .tmp- file in {dir:?}");
}

#[test]
fn a_write_into_a_missing_directory_leaves_nothing() {
    let dir = scratch("cache-write-missing");
    let missing_dir = dir.join("does-not-exist");
    let path = missing_dir.join("lowered-missing.jsonl");

    write_atomic(&path, &seal(b"a\n"));

    assert!(!path.exists());
    assert!(!missing_dir.exists());
    assert!(!has_tmp_file(&dir));
}
