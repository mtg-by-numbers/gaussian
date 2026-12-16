//! The colour and card-type sharing atoms (`atom::SHARES_COLOUR`,
//! `atom::SHARES_TYPE`, CR 105.2, 205.2a, 115.3): a candidate matches when it has
//! a colour or a type in common with the earlier target's signature word the
//! context holds; colourless and multicoloured are not colours, and an unchosen,
//! out-of-range or empty target matches nothing.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, MAX_TARGET_REFS, atom, cmp, needs, sig};

const WHITE: u32 = 1 << sig::COLOURS;
const BLUE: u32 = 2 << sig::COLOURS;
const COLOURLESS: u32 = 32 << sig::COLOURS;
const MULTI: u32 = 64 << sig::COLOURS;
const KIND_A: u32 = 1 << sig::TYPES;
const KIND_B: u32 = 2 << sig::TYPES;

fn shares(kind: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind, cmp: cmp::EQ, value, clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn has(bits: u32) -> Candidate {
    Candidate { sig: u128::from(bits), ..Candidate::default() }
}

#[test]
fn a_candidate_shares_a_colour_with_the_indexed_target() {
    let cx = FilterCx { sigs: [WHITE | BLUE, BLUE, 0, COLOURLESS | MULTI], ..FilterCx::default() };
    let f0 = shares(atom::SHARES_COLOUR, 0);
    for (bits, want) in [(WHITE, true), (BLUE | MULTI, true), (MULTI, false), (COLOURLESS, false), (0, false)] {
        assert_eq!(filter::test(&f0, &has(bits), &cx), want, "{bits:#x}");
    }
    // A colourless or empty target shares no colour, even with a colourless candidate.
    for i in [2, 3] {
        let f = shares(atom::SHARES_COLOUR, i);
        assert!(!filter::test(&f, &has(COLOURLESS | MULTI | WHITE), &cx), "{i}");
    }
}

#[test]
fn a_candidate_shares_a_card_type_with_the_indexed_target() {
    let cx = FilterCx { sigs: [KIND_A | KIND_B, KIND_A, 0, 0], ..FilterCx::default() };
    let (f0, f1) = (shares(atom::SHARES_TYPE, 0), shares(atom::SHARES_TYPE, 1));
    assert!(filter::test(&f0, &has(KIND_B), &cx));
    assert!(!filter::test(&f1, &has(KIND_B), &cx));
    assert!(filter::test(&f1, &has(KIND_A | KIND_B), &cx));
    // Colours are not types.
    assert!(!filter::test(&f0, &has(WHITE), &cx));
}

#[test]
fn an_out_of_range_target_matches_nothing_and_the_atoms_read_the_targets() {
    let cx = FilterCx { sigs: [u32::MAX; MAX_TARGET_REFS], ..FilterCx::default() };
    let f = shares(atom::SHARES_COLOUR, MAX_TARGET_REFS as i16);
    assert!(!filter::test(&f, &has(WHITE), &cx));
    for k in [atom::SHARES_COLOUR, atom::SHARES_TYPE] {
        let f = shares(k, 0);
        assert_ne!(f.needs & needs::TARGETS, 0);
        assert!(f.reads_shared() && !f.reads_name());
    }
}
