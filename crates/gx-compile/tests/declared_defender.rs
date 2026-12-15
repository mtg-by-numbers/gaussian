//! `Filter::AttackedControllerThisCombat` (CR 508.7a, 506.4) compiles to one
//! membership atom: the candidate's declared defender (the seat declared
//! against plus 1, in the high nibble of `Candidate::defender`) is the
//! ability's controller. A negation is the atom's `NE`; the filter reads the
//! defender word and the designation facet; the live attack code in the low
//! nibble never decides it.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_with, fills};
use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{self, Candidate, FilterCx, atom, defender};

fn attacked() -> filter::Filter {
    compile_with(
        &Filter::AttackedControllerThisCombat,
        Site::Other,
        &Subtypes::default(),
        fills::COND,
    )
    .expect("compiles")
}

/// A candidate declared against `seat` (`None`: never declared), attacking
/// now as `live`.
fn cand(declared: Option<u8>, live: u8) -> Candidate {
    Candidate {
        defender: declared.map_or(0, |s| u16::from(s + 1) << defender::DECLARED_SHIFT) | u16::from(live),
        ..Candidate::default()
    }
}

fn cx(you: u8) -> FilterCx {
    FilterCx {
        controller: you,
        ..FilterCx::default()
    }
}

/// One `ATTACKED_CONTROLLER_THIS_COMBAT` atom, and the filter reads the
/// defender word, so the tester fills it.
#[test]
fn it_compiles_to_one_membership_atom_that_reads_the_defender() {
    let f = attacked();
    assert_eq!(f.atoms_n, 1);
    assert_eq!(f.atoms[0].kind, atom::ATTACKED_CONTROLLER_THIS_COMBAT);
    assert!(f.reads_defender());
}

/// Passes exactly when the declared seat is the controller's, whoever the
/// controller is, and whatever it attacks now.
#[test]
fn it_passes_the_declared_seat_alone() {
    let f = attacked();
    for you in 0..4u8 {
        for declared in 0..4u8 {
            for live in [defender::NONE, defender::YOU, defender::OTHER] {
                assert_eq!(
                    filter::test(&f, &cand(Some(declared), live), &cx(you)),
                    declared == you,
                    "you {you}, declared {declared}, live {live}"
                );
            }
        }
        assert!(!filter::test(&f, &cand(None, defender::YOU), &cx(you)));
    }
}

/// "Did not attack you this combat": the negation passes every candidate the
/// positive filter fails, an object never declared included.
#[test]
fn its_negation_is_the_complement() {
    let n = compile_with(
        &Filter::Not(Box::new(Filter::AttackedControllerThisCombat)),
        Site::Other,
        &Subtypes::default(),
        fills::COND,
    )
    .expect("compiles");
    let p = attacked();
    for declared in [None, Some(0), Some(1), Some(3)] {
        let c = cand(declared, defender::NONE);
        assert_ne!(filter::test(&n, &c, &cx(1)), filter::test(&p, &c, &cx(1)));
    }
}

/// "Creature that attacked you": the atom composes with a type clause.
#[test]
fn it_composes_with_a_type() {
    let f = compile_with(
        &Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::AttackedControllerThisCombat,
        ]),
        Site::Other,
        &Subtypes::default(),
        fills::COND,
    )
    .expect("compiles");
    assert!(f.reads_defender());
}
