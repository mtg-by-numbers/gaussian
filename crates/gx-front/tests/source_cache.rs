//! The sealed source-index cache beside the release
//! (`gx_front::ogram::source_cache`): a cold load and a warm load give the same
//! pool, legalities and faces; a truncated cache is detected and rewritten; a
//! cache keyed by another archive SHA-256 is ignored. Needs card data.

gx_alloc::install!();

use gx_front::lower::cache::seal;
use gx_front::ogram::{self, FaceRec, Release, SOURCE_SHA256, source_cache};
use gx_front::sha256;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

/// The release's own files; `oracle-source.jsonl.gz` is left out when a test
/// proves the warm path never opens it.
const FILES: [&str; 4] = [
    "SHA256SUMS",
    "manifest.json",
    ogram::SCHEMA_FILE,
    "faces.jsonl.gz",
];

/// A clean scratch directory holding a release: the pinned release's files
/// symlinked, so each test gets its own directory (and so its own cache).
fn linked(name: &str, with_source: bool) -> Option<PathBuf> {
    let src = ogram::default_dir()?;
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(PathBuf::from))
        .expect("TEST_TMPDIR (Bazel) or CARGO_TARGET_TMPDIR (Cargo)");
    let dir = base.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let mut files = FILES.to_vec();
    if with_source {
        files.push("oracle-source.jsonl.gz");
    }
    for f in files {
        std::os::unix::fs::symlink(src.join(f), dir.join(f)).expect("link release file");
    }
    Some(dir)
}

/// A SHA-256 per face over every field and its raw line, in file order: the
/// full output of [`Release::faces`] without holding every parsed card.
fn faces(rel: &Release) -> Vec<String> {
    let mut out = Vec::new();
    rel.faces(|f: &FaceRec, line| {
        let text = format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            f.oracle_id,
            f.face_index,
            f.layout,
            f.pool,
            f.status,
            f.readings,
            f.card,
            f.printed_pt,
            f.name,
            line
        );
        out.push(sha256::hex(text.as_bytes()));
    })
    .expect("the faces decode");
    out
}

#[test]
fn a_cold_load_and_a_warm_load_agree() {
    let Some(cold_dir) = linked("source-cache-cold", true) else {
        println!("source_cache: SKIP: {}", ogram::ABSENT);
        return;
    };
    let cold = Release::open(&cold_dir).expect("the pinned release checks");
    let pool: BTreeSet<String> = cold.pool().expect("the source index builds");
    let legalities: BTreeMap<String, [u8; 7]> = cold.legalities().expect("the source index builds");
    let cold_faces = faces(&cold);
    let cache = source_cache::path(&cold_dir, SOURCE_SHA256);
    assert!(cache.is_file(), "a cold load writes the source cache");

    // The warm directory has no oracle-source.jsonl.gz at all: only the cache
    // can answer pool, legalities and faces.
    let warm_dir = linked("source-cache-warm", false).expect("a release to link");
    std::fs::copy(&cache, source_cache::path(&warm_dir, SOURCE_SHA256)).expect("copy the cache");
    let warm = Release::open(&warm_dir).expect("the pinned release checks");
    assert_eq!(warm.pool().expect("the cache answers"), pool);
    assert_eq!(warm.legalities().expect("the cache answers"), legalities);
    assert_eq!(faces(&warm), cold_faces);
}

#[test]
fn a_truncated_cache_is_detected_and_rewritten() {
    let Some(dir) = linked("source-cache-whole", true) else {
        println!("source_cache: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let pool = rel.pool().expect("the source index builds");
    let path = source_cache::path(&dir, SOURCE_SHA256);
    let whole = std::fs::read(&path).expect("read the cache");
    std::fs::write(&path, &whole[..whole.len() / 2]).expect("truncate the cache");

    // A fresh directory keeps the process memo (keyed by release directory)
    // out of the way; it gets the truncated cache and the real archive.
    let next = linked("source-cache-short", true).expect("a release to link");
    let short = source_cache::path(&next, SOURCE_SHA256);
    std::fs::copy(&path, &short).expect("copy the truncated cache");
    let warm = Release::open(&next).expect("the pinned release checks");
    assert_eq!(warm.pool().expect("the fallback still answers"), pool);
    let rewritten = std::fs::read(&short).expect("read the rewritten cache");
    assert_eq!(rewritten, whole, "the truncated cache is rewritten whole");
}

#[test]
fn a_cache_keyed_by_another_sha_is_ignored() {
    let Some(dir) = linked("source-cache-other", true) else {
        println!("source_cache: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let pool = rel.pool().expect("the source index builds");
    let next = linked("source-cache-other-use", true).expect("a release to link");

    // A valid cache under the wrong key names an impossible pool. A reader
    // that looked at it instead of the pinned name would return it.
    let other = "0".repeat(64);
    let other_path = source_cache::path(&next, &other);
    assert_ne!(other_path, source_cache::path(&next, SOURCE_SHA256));
    std::fs::write(
        &other_path,
        seal(b"L\tcard\t0000000\nP\tcard\nC\tcard\t00\nR\tcard\ttext\n"),
    )
    .expect("write the other key's cache");

    let warm = Release::open(&next).expect("the pinned release checks");
    assert_eq!(warm.pool().expect("the source index builds"), pool);
    assert!(source_cache::path(&next, SOURCE_SHA256).is_file());
    assert_eq!(
        std::fs::read(&other_path).expect("the other key is untouched"),
        seal(b"L\tcard\t0000000\nP\tcard\nC\tcard\t00\nR\tcard\ttext\n")
    );
}

/// One call or two, the maps are the process's one copy: a second call that
/// copied the cards again would be another allocation.
#[test]
fn the_shared_maps_are_one_allocation() {
    let Some(dir) = linked("source-cache-shared", true) else {
        println!("source_cache: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let again = Release::open(&dir).expect("the pinned release checks");
    let (a, b) = (rel.pool_shared().expect("pool"), again.pool_shared().expect("pool"));
    assert!(Arc::ptr_eq(&a, &b), "the pool is copied per call");
    let (a, b) = (rel.legalities_shared().expect("legalities"), again.legalities_shared().expect("legalities"));
    assert!(Arc::ptr_eq(&a, &b), "the legalities are copied per call");
    let (a, b) = (rel.rules_text_shared().expect("text"), again.rules_text_shared().expect("text"));
    assert!(Arc::ptr_eq(&a, &b), "the rules text is copied per call");
    let (a, b) = (rel.color_identities_shared().expect("colours"), again.color_identities_shared().expect("colours"));
    assert!(Arc::ptr_eq(&a, &b), "the colour identities are copied per call");
    assert_eq!(*rel.pool_shared().expect("pool"), rel.pool().expect("pool"));
}
