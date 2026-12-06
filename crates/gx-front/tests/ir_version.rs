//! `gx-ir` version constant in the lowering cache key and one indexed entry per
//! accepted card (`gx-front::lower::index`), whether the index reads the sealed
//! cache file or is the in-memory fallback of a read-only release directory.

gx_alloc::install!();

use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use std::ops::Range;
use std::sync::Arc;

/// `IR_VERSION` is a hash of gx-ir's sources (D-IR-HASH), never a hand-bumped
/// number: what matters is that it is that hash (so it is the same in every
/// build of the same sources) and that it keys the cache (`cache.rs`'s
/// `ir_version_is_in_the_cache_key` checks a changed version changes the key).
#[test]
fn the_ir_version_is_part_of_the_cache_key() {
    let key = gx_front::lower::cache::key();
    assert_eq!(key.len(), 16);
    assert_eq!(gx_ir::IR_VERSION, gx_ir::schema_hash(gx_ir::IR_SOURCES));
    assert!(!gx_ir::IR_SOURCES.is_empty());
}

/// Checks that every indexed card lowers by id, and that the byte ranges are
/// either all present (each non-empty, sorted and disjoint: the file-backed
/// index) or all absent (the in-memory fallback).
fn check_ranges(index: &Index) {
    assert!(!index.is_empty(), "expected accepted cards in index");
    let mut ranges: Vec<Option<Range<u64>>> = Vec::with_capacity(index.len());
    for id in index.ids() {
        ranges.push(index.byte_range(id));
        let lowered = index
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("lower_one({id}) returned None"));
        assert_eq!(
            lowered.oracle_id, id,
            "lower_one returned oracle_id={} for requested id={id}",
            lowered.oracle_id
        );
    }

    if ranges.iter().all(Option::is_none) {
        return;
    }
    let mut ranges: Vec<Range<u64>> = ranges
        .into_iter()
        .zip(index.ids())
        .map(|(r, id)| r.unwrap_or_else(|| panic!("missing byte_range for {id} beside ranged ids")))
        .collect();
    ranges.sort_unstable_by_key(|r| (r.start, r.end));
    for r in &ranges {
        assert!(r.start < r.end, "empty or inverted byte range {r:?}");
    }
    for pair in ranges.windows(2) {
        assert!(
            pair[0].end <= pair[1].start,
            "overlapping byte ranges {:?} and {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn every_accepted_card_has_a_disjoint_range_and_lowers_by_id() {
    let Some(dir) = ogram::default_dir() else {
        println!("ir_version: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let index = Index::open(&rel).expect("lowered cache index");
    check_ranges(&index);
}

#[test]
fn the_in_memory_index_has_no_ranges_and_passes() {
    let cards = Arc::new(vec![
        Lowered {
            oracle_id: "id-a".to_owned(),
            name: "Standin Alpha".to_owned(),
            ..Lowered::default()
        },
        Lowered {
            oracle_id: "id-b".to_owned(),
            name: "Standin Beta".to_owned(),
            ..Lowered::default()
        },
        Lowered {
            oracle_id: "id-c".to_owned(),
            name: "Standin Gamma".to_owned(),
            ..Lowered::default()
        },
    ]);
    let index = Index::from_cards(cards);
    check_ranges(&index);
}
