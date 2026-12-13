//! Index over the sealed lowered-faces cache (`gx-front::lower::index`):
//! entry count and Oracle-id order match `cached`, lowering 64 spread ids plus
//! the first and last matches `cached` by `Debug`, name lookups resolve to the
//! first card of that name in Oracle-id order, `cached_shared` returns
//! pointer-equal `Arc`s, and indexing plus lowering 200 ids stays under 5% of
//! `cached`'s CPU time on the same thread. Prints ids, counts and timings only;
//! skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::lower::index::{Index, cached_shared};
use gx_front::lower::{self, Lowered};
use gx_front::ogram::{self, Release};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

struct Fixture {
    rel: Release,
    cards: std::sync::Arc<Vec<Lowered>>,
    index: Index,
    cached_ns: u64,
    index_plus_200_ns: u64,
}

/// This thread's CPU time in nanoseconds (Linux `schedstat`), 0 elsewhere.
fn cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or(0)
}

fn fixture() -> Option<&'static Fixture> {
    static FIXTURE: OnceLock<Option<Fixture>> = OnceLock::new();
    FIXTURE
        .get_or_init(|| {
            let dir = ogram::default_dir()?;
            let rel = Release::open(&dir).expect("the pinned release checks");

            let t0 = cpu_ns();
            let cards = lower::cached_shared(&rel).expect("cached lowered cards");
            let cached_ns = cpu_ns().saturating_sub(t0);
            // Under Cargo every test file shares one process (tests/main.rs), and another
            // file may have made the first load already: a second call costs what that
            // one did, and the timing then compares nothing (0 skips the check).
            let t_again = cpu_ns();
            drop(lower::cached_shared(&rel).expect("cached lowered cards"));
            let again_ns = cpu_ns().saturating_sub(t_again);
            let cached_ns = if cached_ns > 2 * again_ns { cached_ns } else { 0 };

            let t1 = cpu_ns();
            let index = Index::open(&rel).expect("lowered cache index");
            let n = index.len();
            let sample_count = 200.min(n);
            let ids_200: Vec<&str> = (0..sample_count)
                .map(|k| {
                    let pos = k * n / sample_count;
                    index.id_at(pos).expect("sampled position in bounds")
                })
                .collect();
            let lowered_200 = index.lower(&ids_200).expect("lower 200 sampled ids");
            let index_plus_200_ns = cpu_ns().saturating_sub(t1);
            assert_eq!(lowered_200.len(), sample_count);

            let ratio_pct = if cached_ns > 0 {
                (index_plus_200_ns as f64) * 100.0 / (cached_ns as f64)
            } else {
                0.0
            };
            println!(
                "lower_index: entries={n} sample={sample_count} cached_ms={:.2} index_plus_200_ms={:.2} ratio_pct={ratio_pct:.2}",
                (cached_ns as f64) / 1_000_000.0,
                (index_plus_200_ns as f64) / 1_000_000.0,
            );

            Some(Fixture {
                rel,
                cards,
                index,
                cached_ns,
                index_plus_200_ns,
            })
        })
        .as_ref()
}

fn skip() {
    println!("lower_index: SKIP: {}", ogram::ABSENT);
}

#[test]
fn index_entries_and_order_match_cached() {
    let Some(f) = fixture() else { return skip() };
    assert_eq!(f.index.len(), f.cards.len());
    assert!(!f.index.is_empty());

    let indexed_ids: Vec<&str> = f.index.ids().collect();
    assert_eq!(indexed_ids.len(), f.cards.len());
    for (i, card) in f.cards.iter().enumerate() {
        assert_eq!(indexed_ids[i], card.oracle_id.as_str());
        assert_eq!(f.index.id_at(i), Some(card.oracle_id.as_str()));
        assert_eq!(f.index.position(&card.oracle_id), Some(i));
        assert_eq!(
            f.index.name_of(&card.oracle_id),
            Some(card.name.as_str()),
            "name mismatch for oracle_id={}",
            card.oracle_id
        );
    }
}

#[test]
fn lower_sample_and_endpoints_match_cached() {
    let Some(f) = fixture() else { return skip() };
    let n = f.cards.len();
    assert!(n >= 64, "expected at least 64 lowered cards, got {n}");

    // First, last, and 64 ids spread evenly across the index, queried in a
    // non-sorted order to prove Index::lower preserves caller order.
    let mut positions = Vec::with_capacity(66);
    positions.push(n - 1);
    positions.push(0);
    let step = n / 64;
    for k in 0..64 {
        positions.push((k * step).min(n - 1));
    }

    let ids: Vec<&str> = positions
        .iter()
        .map(|&p| f.cards[p].oracle_id.as_str())
        .collect();
    let lowered = f.index.lower(&ids).expect("lower requested ids");
    assert_eq!(lowered.len(), positions.len());

    for (&pos, got) in positions.iter().zip(&lowered) {
        let expected = &f.cards[pos];
        assert_eq!(
            format!("{got:?}"),
            format!("{expected:?}"),
            "lowered mismatch at position={pos} oracle_id={}",
            expected.oracle_id
        );
    }

    // Single-entry helpers agree on endpoints and reject unknown ids cleanly.
    let first = f
        .index
        .lower_one(&f.cards[0].oracle_id)
        .expect("lower_one first")
        .expect("first present");
    assert_eq!(format!("{first:?}"), format!("{:?}", f.cards[0]));

    let last = f
        .index
        .lower_at(n - 1)
        .expect("lower_at last")
        .expect("last present");
    assert_eq!(format!("{last:?}"), format!("{:?}", f.cards[n - 1]));

    assert!(
        f.index
            .lower_one("nonexistent-oracle-id")
            .expect("ok")
            .is_none()
    );
    assert!(f.index.lower_at(n).expect("ok").is_none());
    assert!(f.index.lower(["nonexistent-oracle-id"]).is_err());
    assert!(f.index.lower::<[&str; 0], _>([]).expect("empty").is_empty());
}

#[test]
fn name_lookups_match_first_in_oracle_id_order() {
    let Some(f) = fixture() else { return skip() };
    let mut first_by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, c) in f.cards.iter().enumerate() {
        first_by_name.entry(c.name.as_str()).or_insert(i);
    }
    for (name, expected_pos) in first_by_name {
        let expected_id = f.cards[expected_pos].oracle_id.as_str();
        assert_eq!(
            f.index.position_by_name(name),
            Some(expected_pos),
            "position_by_name mismatch for oracle_id={expected_id}"
        );
        assert_eq!(
            f.index.id_by_name(name),
            Some(expected_id),
            "id_by_name mismatch for oracle_id={expected_id}"
        );
    }
}

#[test]
fn cached_shared_returns_pointer_equal_arcs() {
    let Some(f) = fixture() else { return skip() };
    let a = cached_shared(&f.rel).expect("first cached_shared");
    let b = lower::cached_shared(&f.rel).expect("second cached_shared");
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(a.len(), f.cards.len());
}

#[test]
fn the_shared_readers_hand_out_one_allocation() {
    let Some(f) = fixture() else { return skip() };
    let (c1, v1) = lower::cached_with_verdicts_shared(&f.rel).expect("first call");
    let (c2, v2) = lower::cached_with_verdicts_shared(&f.rel).expect("second call");
    assert!(Arc::ptr_eq(&c1, &c2), "a second call copied the cards again");
    assert!(Arc::ptr_eq(&v1, &v2), "a second call copied the verdicts again");
    assert!(Arc::ptr_eq(&v1, &lower::verdicts_shared(&f.rel).expect("verdicts")));
    assert!(Arc::ptr_eq(&c1, &f.cards));
    // The owned readers stay deep copies of the same tables.
    assert_eq!(lower::cached(&f.rel).expect("owned").len(), c1.len());
    assert_eq!(lower::verdicts(&f.rel).expect("owned"), *v1);
}

#[test]
fn index_build_plus_200_ids_under_five_percent_of_cached_cpu() {
    let Some(f) = fixture() else { return skip() };
    if f.cached_ns == 0 {
        // Non-Linux environment without /proc/thread-self/schedstat, or a load
        // another test of this binary made first.
        return;
    }
    assert!(
        f.index_plus_200_ns * 100 < f.cached_ns * 5,
        "index + 200 ids took {:.2}% of cached CPU ({} ns vs {} ns)",
        (f.index_plus_200_ns as f64) * 100.0 / (f.cached_ns as f64),
        f.index_plus_200_ns,
        f.cached_ns,
    );
}
