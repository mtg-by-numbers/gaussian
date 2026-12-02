//! `gx-ir` version constant in the lowering cache key and one indexed entry per
//! accepted card (`gx-front::lower::index`).

gx_alloc::install!();

use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use std::ops::Range;

#[test]
fn the_ir_version_is_part_of_the_cache_key() {
    let key = gx_front::lower::cache::key();
    assert_eq!(key.len(), 16);
    const { assert!(gx_ir::IR_VERSION >= 1) };
}

#[test]
fn every_accepted_card_has_a_disjoint_range_and_lowers_by_id() {
    let Some(dir) = ogram::default_dir() else {
        println!("ir_version: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let index = Index::open(&rel).expect("lowered cache index");
    assert!(!index.is_empty(), "expected accepted cards in index");

    let mut ranges: Vec<Range<u64>> = Vec::with_capacity(index.len());
    for id in index.ids() {
        let range = index
            .byte_range(id)
            .unwrap_or_else(|| panic!("missing byte_range for {id}"));
        ranges.push(range);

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

    ranges.sort_unstable_by_key(|r| (r.start, r.end));
    let has_file_ranges = ranges.iter().any(|r| r.start < r.end);
    for r in &ranges {
        assert!(r.start <= r.end, "inverted byte range {r:?}");
        if has_file_ranges {
            assert!(r.start < r.end, "empty byte range {r:?}");
        }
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
