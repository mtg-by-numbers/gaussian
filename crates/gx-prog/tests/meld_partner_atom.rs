//! The meld-partner atom (`atom::MELD_PARTNER`, CR 701.42b, 201.2a): a candidate
//! matches when its name id is the one the context holds for the source's pair;
//! a source with no pair holds none and nothing matches.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, atom, cmp};

fn partner(op: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind: atom::MELD_PARTNER, cmp: op, value: 1, clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn named(name: u32) -> Candidate {
    Candidate { name, ..Candidate::default() }
}

#[test]
fn a_candidate_is_the_partner_when_it_bears_its_name() {
    let cx = FilterCx { meld_name: 7, ..FilterCx::default() };
    let (eq, ne) = (partner(cmp::EQ), partner(cmp::NE));
    for (name, want) in [(7, true), (8, false), (0, false)] {
        assert_eq!(filter::test(&eq, &named(name), &cx), want, "{name}");
        assert_eq!(filter::test(&ne, &named(name), &cx), !want, "{name}");
    }
}

#[test]
fn a_source_with_no_pair_has_no_partner() {
    let eq = partner(cmp::EQ);
    assert!(!filter::test(&eq, &named(0), &FilterCx::default()));
    assert!(!filter::test(&eq, &named(7), &FilterCx::default()));
}

#[test]
fn only_this_atom_asks_for_the_partner() {
    assert!(partner(cmp::EQ).reads_meld_partner());
    assert!(!Filter::ANY.reads_meld_partner());
}
