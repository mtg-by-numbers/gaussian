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

/// CR 110.4: an artifact and an enchantment that are both kindred share a card type and no permanent type.
#[test]
fn kindred_is_a_shared_card_type_and_no_permanent_type() {
    use gx_prog::subtype_kinds::ty::{ARTIFACT, ENCHANTMENT, INSTANT, KINDRED, SORCERY};
    let bits = |t: u16| u32::from(t) << sig::TYPES;
    let cx = FilterCx {
        sigs: [bits(KINDRED | ENCHANTMENT), bits(INSTANT | SORCERY), 0, 0],
        ..FilterCx::default()
    };
    let passes = |value, t| filter::test(&shares(atom::SHARES_TYPE, value), &has(bits(t)), &cx);
    let permanent = |i: i16| i | atom::OF_PERMANENT_TYPE;
    assert!(passes(0, KINDRED | ARTIFACT) && !passes(permanent(0), KINDRED | ARTIFACT));
    assert!(passes(permanent(0), ENCHANTMENT));
    assert!(passes(1, INSTANT) && !passes(permanent(1), INSTANT | SORCERY));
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

/// CR 205.3m, 702.73a: two objects share a creature type only when each has one: every type goes
/// with any type, and an object with no creature type shares none, with one of every type either.
#[test]
fn alike_by_creature_type_needs_a_type_of_both() {
    use gx_prog::filter::{ALL_CREATURE_SUBTYPE, host_ref::HostRef};
    let of = |id: u16| {
        let mut ids = Candidate::default().subtypes;
        ids[0] = id;
        ids
    };
    let some = shares(atom::ALIKE, atom::OF_CREATURE_TYPE);
    let mut none = some;
    none.atoms[0].cmp = cmp::NE;
    for (first, second, want) in [
        (7, 7, true),
        (7, 8, false),
        (ALL_CREATURE_SUBTYPE, 8, true),
        (7, ALL_CREATURE_SUBTYPE, true),
        (ALL_CREATURE_SUBTYPE, ALL_CREATURE_SUBTYPE, true),
        (0, 7, false),
        (ALL_CREATURE_SUBTYPE, 0, false),
        (0, ALL_CREATURE_SUBTYPE, false),
        (0, 0, false),
    ] {
        let event_ref = HostRef { obj: 9, creature_types: of(first), name: 0, sig: 0 };
        let cx = FilterCx { event_ref, ..FilterCx::default() };
        let c = Candidate { subtypes: of(second), ..Candidate::default() };
        assert_eq!(filter::test(&some, &c, &cx), want, "{first} {second}");
        assert_eq!(filter::test(&none, &c, &cx), !want, "{first} {second}");
    }
    assert!(some.reads_shared() && some.reads_subtypes());
}
