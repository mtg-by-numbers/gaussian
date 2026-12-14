//! The census written away from the release tree (`gx_front::lower::census_into`):
//! the four fixed-name files, the key in `key.txt`, and the same cards and
//! verdicts the census pass returns. The data test needs the pinned release and
//! skips (saying so) without one; the others need no card data.

gx_alloc::install!();

use gx_front::lower::{self, cache};
use gx_front::{json, ogram};
use std::path::{Path, PathBuf};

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

fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split(|&b| b == b'\n').filter(|l| !l.is_empty())
}

#[test]
fn census_into_writes_the_four_files_the_census_returns() {
    let Some(dir) = ogram::default_dir() else {
        println!("census_out: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let out = scratch("census-out");
    lower::census_into(&rel, &out).expect("the census writes out of the release tree");

    for name in ["lowered.jsonl", "lowered.idx", "verdicts.tsv", "key.txt"] {
        assert!(out.join(name).is_file(), "census_into wrote no {name}");
    }

    // key.txt holds this lowering's cache key, one hex line.
    let key = std::fs::read_to_string(out.join("key.txt")).expect("key.txt");
    assert_eq!(key.trim(), cache::key());

    // lowered.jsonl unseals and holds the cards lower::census returns.
    let sealed = std::fs::read(out.join("lowered.jsonl")).expect("lowered.jsonl");
    let body = cache::unseal(&sealed).expect("lowered.jsonl is sealed");
    let ids: Vec<String> = lines(body)
        .map(|l| ogram::FaceRec::of(json::parse(l).expect("a lowered face")).oracle_id)
        .collect();
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    // A multi-face card keeps all its face lines, consecutively (CR 712.1); a
    // split card's combined face 0 has no line of its own (CR 709.4).
    let faces: usize = cards.iter().map(lower::faces::records).sum();
    assert_eq!(ids.len(), faces, "one line per face of each lowered card");
    let mut grouped = ids.clone();
    grouped.dedup();
    assert_eq!(
        grouped.len(),
        cards.len(),
        "a card's face lines are consecutive"
    );
    assert_eq!(ids.first(), Some(&cards[0].oracle_id));
    assert_eq!(
        ids.last(),
        Some(&cards[cards.len() - 1].oracle_id),
        "cards come back in Oracle-id order"
    );

    // verdicts.tsv parses with the cache's codec to the census's verdicts.
    let vbytes = std::fs::read(out.join("verdicts.tsv")).expect("verdicts.tsv");
    let parsed = cache::parse_verdicts(&vbytes).expect("verdicts.tsv is sealed and parses");
    let (_cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("verdicts");
    assert_eq!(parsed, *verdicts);
}

#[test]
fn the_shared_census_is_read_only_when_its_key_is_current() {
    // No card data: a stand-in census tree, and the key check as its route.
    let root = scratch("census-runfile");
    let census = root.join("crates/gx-front/census");
    std::fs::create_dir_all(&census).expect("census dir");
    let runfile = Path::new("crates/gx-front/census/key.txt");
    let key = cache::key();
    std::fs::write(census.join("key.txt"), format!("{key}\n")).expect("key.txt");

    assert_eq!(
        cache::census_dir_with(Some(runfile), Some(&root), &key, false),
        Some(census.clone()),
        "a census made at this key is read"
    );
    assert_eq!(
        cache::census_dir_with(Some(runfile), Some(&root), "0000000000000000", false),
        None,
        "a census made at another key is not read"
    );
    assert_eq!(
        cache::census_dir_with(Some(runfile), None, &key, false),
        None,
        "a runfile without TEST_SRCDIR or RUNFILES_DIR names nothing"
    );
}

#[test]
#[should_panic(expected = "a stale census is an error")]
fn a_stale_shared_census_panics_under_the_gate() {
    let root = scratch("census-runfile-stale");
    let census = root.join("crates/gx-front/census");
    std::fs::create_dir_all(&census).expect("census dir");
    std::fs::write(census.join("key.txt"), "0000000000000000\n").expect("key.txt");
    let runfile = Path::new("crates/gx-front/census/key.txt");
    let _ = cache::census_dir_with(Some(runfile), Some(&root), &cache::key(), true);
}
