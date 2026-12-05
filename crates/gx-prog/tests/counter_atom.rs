//! The counters atom (CR 122.1): `value` packs the kind in the low byte and
//! the threshold in the high byte, and the tester compares the candidate's
//! count with the threshold under the atom's comparison. A filter with the
//! atom says it reads counters and which kind; one without says neither.

gx_alloc::install!();

use gx_prog::filter::{Atom, Candidate, Filter, FilterCx, atom, cmp, needs, test};

/// A filter with the one counters atom `kind cmp threshold`.
fn counting(kind: u8, code: u8, threshold: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::COUNTERS,
        cmp: code,
        value: (threshold << 8) | i16::from(kind),
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn passes(f: &Filter, n: i16) -> bool {
    let c = Candidate {
        counters: n,
        ..Candidate::default()
    };
    test(f, &c, &FilterCx::EMPTY)
}

/// Each comparison against the threshold 1 (CR 122.1): the counts 0, 1, 2.
#[test]
fn every_comparison_reads_the_threshold() {
    for (code, want) in [
        (cmp::EQ, [false, true, false]),
        (cmp::NE, [true, false, true]),
        (cmp::LT, [true, false, false]),
        (cmp::LE, [true, true, false]),
        (cmp::GT, [false, false, true]),
        (cmp::GE, [false, true, true]),
    ] {
        let got = [0, 1, 2].map(|n| passes(&counting(1, code, 1), n));
        assert_eq!(got, want, "comparison code {code}");
    }
}

/// The filter says it reads counters, and of which kind; the words keep it.
#[test]
fn the_filter_names_the_kind_it_reads() {
    let f = counting(6, cmp::GE, 4);
    assert!(f.reads_counters() && f.needs & needs::COUNTERS != 0 && f.counter_kinds());
    assert_eq!(f.counter_kind(), 6);
    let mut words = vec![0u32; f.words()];
    f.encode(&mut words);
    let dec = Filter::decode(&words).expect("decodes");
    assert!(dec.reads_counters() && dec.counter_kind() == 6);
    assert!(!Filter::ANY.reads_counters() && Filter::ANY.counter_kind() == 0);
}

/// Two atoms of different kinds cannot share one count.
#[test]
fn two_kinds_are_not_one_count() {
    let mut f = counting(1, cmp::GE, 1);
    f.atoms[1] = Atom {
        value: (1 << 8) | 2,
        ..f.atoms[0]
    };
    f.atoms_n = 2;
    assert!(!f.counter_kinds());
}
