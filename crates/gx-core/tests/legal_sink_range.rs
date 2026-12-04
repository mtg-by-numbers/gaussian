//! `Sink::push_range` takes a contiguous ascending run of codes in O(1) and
//! behaves exactly as the same codes pushed one by one (a `Choose NAME` list
//! is one run of up to tens of thousands of codes).

gx_alloc::install!();

use gx_core::legal::Sink;

fn one_by_one(sink: &mut Sink, runs: &[(u32, u32)]) -> bool {
    for &(base, len) in runs {
        for c in base..base + len {
            if !sink.push(c) {
                return false;
            }
        }
    }
    true
}

/// A run and the same codes one at a time leave the same `out`, count,
/// `found` and disorder, whether `want` falls before, inside or after it.
#[test]
fn a_range_matches_pushing_each_code() {
    let runs: &[(u32, u32)] = &[(3, 4), (10, 5)];
    for want in [0u32, 2, 3, 4, 8, 9, 12, 100] {
        let mut a = [0u32; 6];
        let mut b = [0u32; 6];
        let (mut sa, mut sb) = (Sink::all(&mut a), Sink::all(&mut b));
        let mut sa_nth = Sink::nth(want);
        let mut sb_nth = Sink::nth(want);
        let ra = runs.iter().all(|&(base, len)| sa.push_range(base, len));
        let rb = one_by_one(&mut sb, runs);
        assert_eq!(ra, rb, "all, return");
        assert_eq!((sa.count(), sa.disorder()), (sb.count(), sb.disorder()));
        let na = runs.iter().all(|&(base, len)| sa_nth.push_range(base, len));
        let nb = one_by_one(&mut sb_nth, runs);
        assert_eq!(na, nb, "nth({want}), return");
        assert_eq!(sa_nth.found(), sb_nth.found(), "nth({want}) found");
        assert_eq!(sa_nth.count(), sb_nth.count(), "nth({want}) count");
        assert_eq!(a, b, "out");
    }
}

/// A run that starts at or below the last code is out of canonical order, once.
#[test]
fn a_range_out_of_order_counts_disorder() {
    let mut out = [0u32; 8];
    let mut s = Sink::all(&mut out);
    assert!(s.push_range(5, 3));
    assert!(s.push_range(7, 2));
    assert_eq!(s.disorder(), 1);
    assert_eq!(s.count(), 5);
}

/// An empty run changes nothing.
#[test]
fn an_empty_range_is_a_no_op() {
    let mut s = Sink::all(&mut []);
    assert!(s.push_range(9, 0));
    assert!(s.push_range(1, 0));
    assert_eq!((s.count(), s.disorder()), (0, 0));
}
