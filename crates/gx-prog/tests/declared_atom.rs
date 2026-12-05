//! The `ATTACKED_CONTROLLER_THIS_COMBAT` atom (CR 508.7a, 506.4): it holds
//! when the candidate's declared defender (seat plus 1 in the high nibble of
//! `Candidate::defender`) equals the filter context's controller; it is read
//! from the defender word (`reads_defender`) and the designation facet, and it
//! leaves the live `ATTACKING_SEAT` atom reading the low nibble alone.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, atom, cmp, defender, needs};
use gx_prog::op::spec::facet;

fn with(kind: u8, op: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: op,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn cand(declared: u8, live: u8) -> Candidate {
    Candidate {
        defender: declared << defender::DECLARED_SHIFT | live,
        ..Candidate::default()
    }
}

fn cx(you: u8) -> FilterCx {
    FilterCx {
        controller: you,
        ..FilterCx::default()
    }
}

#[test]
fn it_holds_when_the_declared_seat_is_the_controller() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::EQ, 1);
    assert!(filter::test(&f, &cand(3, defender::NONE), &cx(2)));
    assert!(!filter::test(&f, &cand(3, defender::YOU), &cx(1)));
    assert!(
        !filter::test(&f, &cand(0, defender::YOU), &cx(0)),
        "0: none declared"
    );
    assert!(filter::test(&f, &cand(1, defender::OTHER), &cx(0)));
}

#[test]
fn ne_is_the_complement() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::NE, 1);
    assert!(!filter::test(&f, &cand(3, defender::NONE), &cx(2)));
    assert!(filter::test(&f, &cand(0, defender::NONE), &cx(2)));
}

#[test]
fn it_reads_the_defender_word_and_the_designation_facet() {
    let f = with(atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::EQ, 1);
    assert!(f.reads_defender());
    assert_ne!(f.needs & needs::DEFENDER, 0);
    assert_ne!(f.ctx_reads & facet::DESIGNATION, 0);
}

/// The live atom ignores the declared nibble.
#[test]
fn the_live_attack_atom_reads_the_low_nibble_alone() {
    let f = with(atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU));
    assert!(filter::test(&f, &cand(3, defender::YOU), &cx(0)));
    assert!(!filter::test(&f, &cand(3, defender::OTHER), &cx(0)));
}
