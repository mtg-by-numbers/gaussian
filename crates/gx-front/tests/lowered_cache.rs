//! Integrity sealing and atomic writes for the lowering caches
//! (`gx-front::lower::cache`). Needs no card data.

gx_alloc::install!();

use gx_front::lower::cache::{LOWER_SOURCES, seal, seal_owned, unseal, write_atomic};
use gx_front::lower::evict::KEEP_KEYS;
use std::collections::BTreeSet;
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
fn sealing_in_place_gives_the_same_bytes() {
    for body in [&b""[..], b"a\nb\n", b"abc"] {
        assert_eq!(seal_owned(body.to_vec()), seal(body));
    }
}

#[test]
fn a_sealed_body_without_trailing_newline_reads_back() {
    assert_eq!(unseal(&seal(b"abc")), Some(&b"abc"[..]));
    assert_eq!(unseal(&seal(b"a\nb")), Some(&b"a\nb"[..]));
    let sealed = seal(b"abc");
    assert_eq!(unseal(&sealed[..sealed.len() - 1]), None);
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

#[test]
fn a_write_into_a_read_only_directory_leaves_nothing() {
    use std::os::unix::fs::PermissionsExt;

    // A shared census lands in read-only runfiles (D-AP12): a reader that
    // re-derives must read on, never fail on the write.
    let dir = scratch("cache-write-readonly");
    let path = dir.join("lowered-readonly.jsonl");
    let original = std::fs::metadata(&dir).expect("metadata").permissions();
    let mut readonly = original.clone();
    readonly.set_mode(0o555);
    std::fs::set_permissions(&dir, readonly).expect("make the directory read-only");

    write_atomic(&path, &seal(b"a\n"));

    std::fs::set_permissions(&dir, original).expect("restore the directory");
    assert!(!path.exists());
    assert!(!has_tmp_file(&dir), "leftover .tmp- file in {dir:?}");
}

/// Files under `src/` that are not lowering inputs: the module list, the
/// key's own hash (a change there changes every key already) and the key's
/// tests.
const NOT_LOWERING_INPUTS: [&str; 4] = [
    "lib.rs",
    "sha256.rs",
    "lower/key_tests.rs",
    // The shared census binary (D-AP12): a reader of the lowering, not an input.
    "bin/gx-census.rs",
];

/// Every `.rs` file under `src/`, named the way [`LOWER_SOURCES`] names it:
/// relative to `src/lower/`, so a file directly under `src/` is `../<name>.rs`.
fn collect_rs(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("read src dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_rs(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let rel = path
                .strip_prefix(root)
                .expect("relative path")
                .to_str()
                .expect("utf-8 path")
                .replace('\\', "/");
            if NOT_LOWERING_INPUTS.contains(&rel.as_str()) {
                continue;
            }
            let name = match rel.strip_prefix("lower/") {
                Some(inner) => inner.to_owned(),
                None => format!("../{rel}"),
            };
            out.insert(name);
        }
    }
}

#[test]
fn every_lowering_source_is_in_lower_sources() {
    let cargo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bazel_dir = Path::new("crates/gx-front/src");
    let src_dir = if cargo_dir.join("lower").is_dir() {
        cargo_dir
    } else if bazel_dir.join("lower").is_dir() {
        bazel_dir.to_path_buf()
    } else {
        panic!("src/lower directory not found under {cargo_dir:?} or {bazel_dir:?}");
    };

    let mut on_disk = BTreeSet::new();
    collect_rs(&src_dir, &src_dir, &mut on_disk);
    assert!(
        on_disk.contains("../lower.rs") && on_disk.contains("cache.rs"),
        "expected lowering source files in {src_dir:?}"
    );

    let mut listed = BTreeSet::new();
    for &(name, text) in LOWER_SOURCES {
        assert!(!text.is_empty(), "empty source for {name}");
        assert!(
            listed.insert(name.to_owned()),
            "duplicate entry {name} in LOWER_SOURCES"
        );
    }
    assert!(
        listed.remove("../../readings.toml"),
        "../../readings.toml missing from LOWER_SOURCES"
    );
    assert!(listed.remove("lanes/ORDER"), "lanes/ORDER not listed");
    let missing: Vec<&String> = on_disk.difference(&listed).collect();
    let extra: Vec<&String> = listed.difference(&on_disk).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "LOWER_SOURCES drifted from src/: missing {missing:?}, not on disk {extra:?}"
    );
}

/// Writes `path` with an mtime `age_secs` before a fixed base time.
fn touch(path: &Path, age_secs: u64) {
    std::fs::write(path, b"x").expect("write");
    let t = std::time::SystemTime::UNIX_EPOCH
        + std::time::Duration::from_secs(2_000_000_000 - age_secs);
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(t)
        .expect("set mtime");
}

#[test]
fn eviction_keeps_the_newest_keys_and_the_written_one() {
    let n = u64::try_from(KEEP_KEYS).expect("small") + 4;
    let last = n - 1;
    let dir = scratch("cache-evict");
    for own in ["faces.jsonl.gz", "oracle-source.jsonl.gz", "manifest.json"] {
        touch(&dir.join(own), 10_000);
    }
    // Four keys of each kind more than are kept; key 0 is the oldest.
    for i in 0..n {
        let age = 1000 - i * 10;
        touch(&dir.join(format!("lowered-k{i}.jsonl")), age);
        touch(&dir.join(format!("lowered-k{i}.idx")), age);
        touch(&dir.join(format!("verdicts-k{i}.tsv")), age);
        touch(&dir.join(format!("cmdr-decks-v1-k{i}.tsv")), age);
        touch(&dir.join(format!("names-k{i}.tsv")), age);
    }
    // The key just written is the oldest, and must survive.
    write_atomic(&dir.join("lowered-k0.jsonl"), &seal(b"a\n"));
    let has = |n: &str| dir.join(n).exists();
    assert!(has("lowered-k0.jsonl") && has("lowered-k0.idx"));
    for i in 5..n {
        assert!(has(&format!("lowered-k{i}.jsonl")), "k{i}");
    }
    for i in 1..5 {
        assert!(!has(&format!("lowered-k{i}.jsonl")), "k{i} jsonl");
        assert!(!has(&format!("lowered-k{i}.idx")), "k{i} idx");
    }
    // Other kinds are evicted only by their own writes; the release is untouched.
    assert!(has("verdicts-k1.tsv") && has("cmdr-decks-v1-k1.tsv"));
    for own in ["faces.jsonl.gz", "oracle-source.jsonl.gz", "manifest.json"] {
        assert!(has(own), "{own}");
    }
    write_atomic(&dir.join(format!("verdicts-k{last}.tsv")), &seal(b"a\n"));
    write_atomic(&dir.join(format!("cmdr-decks-v1-k{last}.tsv")), &seal(b"a\n"));
    assert!(!has("verdicts-k0.tsv") && !has("cmdr-decks-v1-k3.tsv"));
    assert!(has("verdicts-k5.tsv") && has("cmdr-decks-v1-k5.tsv"));
    write_atomic(&dir.join(format!("names-k{last}.tsv")), &seal(b"a\n"));
    assert!(!has("names-k0.tsv") && !has("names-k3.tsv") && has("names-k5.tsv"));
    assert!(!has_tmp_file(&dir));
}
