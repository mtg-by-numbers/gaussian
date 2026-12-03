//! "Not the card the source became": `ObjRef::SourceCard` compiles to one
//! `SOURCE_CARD` atom that compares slots, not incarnations (CR 400.7), so a
//! card that moved is still the same card for "another" (CR 400.7e, 603.6).

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::filter::{Candidate, FilterCx, atom, cmp};

/// The filter "not the card the source became" (`Not(SameObject(SourceCard))`).
fn not_the_source_card() -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::SourceCard)))
}

/// A candidate object reference: `slot | incarnation << 16` (01, CR 400.7).
fn obj(slot: u16, incarnation: u16) -> u32 {
    u32::from(slot) | u32::from(incarnation) << 16
}

#[test]
fn source_card_compiles_to_one_atom() {
    let f = filter::compile(&not_the_source_card(), Site::Other, &Subtypes::default())
        .expect("the source's card compiles");
    assert_eq!(f.atoms_n, 1);
    assert_eq!(f.atoms[0].kind, atom::SOURCE_CARD);
    assert_eq!(f.atoms[0].cmp, cmp::NE);
    assert_eq!(f.atoms[0].value, 1);
}

/// CR 400.7: the card the source became in its new zone is a new object (a new
/// incarnation, the same slot), and the atom still calls it the source's card.
#[test]
fn source_card_compares_slots_not_incarnations() {
    let f = filter::compile(&not_the_source_card(), Site::Other, &Subtypes::default())
        .expect("the source's card compiles");
    // The source is the ability's object before the move; the candidate is the
    // card it became in the graveyard: same slot, next incarnation.
    let cx = FilterCx {
        controller: 0,
        source: obj(7, 3),
        attached: 0,
    };
    let moved = Candidate {
        obj: obj(7, 4),
        ..Candidate::default()
    };
    assert!(
        !gx_prog::filter::test(&f, &moved, &cx),
        "same card: NE fails"
    );
    let other = Candidate {
        obj: obj(8, 4),
        ..Candidate::default()
    };
    assert!(
        gx_prog::filter::test(&f, &other, &cx),
        "another card: NE holds"
    );
    let same = Candidate {
        obj: obj(7, 3),
        ..Candidate::default()
    };
    assert!(!gx_prog::filter::test(&f, &same, &cx), "the source itself");
}
