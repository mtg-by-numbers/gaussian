//! The name-sharing atom (`atom::SHARES_NAME`, CR 201.2a, 115.3): a candidate
//! matches when its name id is the one the context holds for the earlier
//! target; an unchosen, nameless or out-of-range target matches nothing, and the
//! atom reads the same needs bit as the target relation.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, MAX_TARGET_REFS, atom, cmp, needs};

fn shares(op: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind: atom::SHARES_NAME, cmp: op, value, clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn named(name: u32) -> Candidate {
    Candidate { name, ..Candidate::default() }
}

#[test]
fn a_candidate_shares_the_name_of_the_indexed_target() {
    let cx = FilterCx { names: [7, 0, 9, 0], ..FilterCx::default() };
    let (eq0, ne0) = (shares(cmp::EQ, 0), shares(cmp::NE, 0));
    let eq2 = shares(cmp::EQ, 2);
    for (name, want0, want2) in [(7, true, false), (9, false, true), (8, false, false), (0, false, false)] {
        assert_eq!(filter::test(&eq0, &named(name), &cx), want0, "{name}");
        assert_eq!(filter::test(&ne0, &named(name), &cx), !want0, "{name}");
        assert_eq!(filter::test(&eq2, &named(name), &cx), want2, "{name}");
    }
}

#[test]
fn an_unchosen_or_out_of_range_target_matches_nothing() {
    let cx = FilterCx { names: [7, 0, 0, 0], ..FilterCx::default() };
    for v in [1, MAX_TARGET_REFS as i16] {
        let f = shares(cmp::EQ, v);
        assert!(!filter::test(&f, &named(7), &cx));
        assert!(!filter::test(&f, &named(0), &cx));
    }
}

#[test]
fn the_atom_asks_for_the_targets_and_reads_the_name() {
    let f = shares(cmp::EQ, 0);
    assert_ne!(f.needs & needs::TARGETS, 0);
    assert!(f.reads_name());
    assert!(!shares(cmp::EQ, 0).reads_subtypes());
}
