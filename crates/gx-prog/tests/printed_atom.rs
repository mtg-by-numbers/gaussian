//! The printed-ability atom (CR 702.29b, 702.77b): cycling and reinforce exist
//! in every zone, so the tester compares the candidate's printed kinds with the
//! atom's mask whatever zone its signature names. A filter with the atom says
//! it reads them; one without says not.

gx_alloc::install!();

use gx_prog::filter::atom::printed::{CYCLING, REINFORCE};
use gx_prog::filter::{Atom, Candidate, Filter, FilterCx, atom, cmp, needs, sig, test};

fn has(mask: u8, code: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::PRINTED,
        cmp: code,
        value: i16::from(mask),
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn passes(f: &Filter, printed: u8, zone: u32) -> bool {
    let c = Candidate {
        sig: 1u128 << (sig::ZONE + zone),
        printed,
        ..Candidate::default()
    };
    test(f, &c, &FilterCx::EMPTY)
}

/// Every zone (library 0 .. command 6) reads the same kinds.
#[test]
fn a_kind_is_had_in_every_zone() {
    let f = has(CYCLING, cmp::EQ);
    for zone in 0..7 {
        assert!(passes(&f, CYCLING, zone), "zone {zone}");
        assert!(!passes(&f, 0, zone), "zone {zone}");
        assert!(!passes(&f, REINFORCE, zone), "zone {zone}");
    }
}

/// A mask of both kinds is "cycling or reinforce"; `NE` is "neither".
#[test]
fn a_mask_is_any_of_its_kinds() {
    let either = has(CYCLING | REINFORCE, cmp::EQ);
    assert!(passes(&either, CYCLING, 0) && passes(&either, REINFORCE, 3));
    assert!(!passes(&either, 0, 0));
    let neither = has(CYCLING | REINFORCE, cmp::NE);
    assert!(passes(&neither, 0, 0) && !passes(&neither, CYCLING, 0));
}

/// The filter says it reads printed kinds, the words keep it, and a filter
/// without the atom does not.
#[test]
fn the_filter_says_it_reads_printed_kinds() {
    let f = has(CYCLING, cmp::EQ);
    assert!(f.reads_printed() && f.needs & needs::PRINTED != 0);
    let mut words = vec![0u32; f.words()];
    f.encode(&mut words);
    assert!(Filter::decode(&words).expect("decodes").reads_printed());
    assert!(!Filter::ANY.reads_printed());
}
