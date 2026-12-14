//! "Not the card the source became": `ObjRef::SourceCard` compiles to one
//! `SOURCE_CARD` atom that compares full `ObjRef` identity against
//! `FilterCx::source_card` (incarnation included; CR 400.7, 400.7e, 603.6,
//! 704.5d), so only the exact new object the source became in its public
//! destination zone matches — never a later incarnation in the same slot.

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
    let f = filter::compile_with(
        &not_the_source_card(),
        Site::Other,
        &Subtypes::default(),
        gx_prog::filter::needs::SOURCE_CARD,
    )
        .expect("the source's card compiles");
    assert_eq!(f.atoms_n, 1);
    assert_eq!(f.atoms[0].kind, atom::SOURCE_CARD);
    assert_eq!(f.atoms[0].cmp, cmp::NE);
    assert_eq!(f.atoms[0].value, 1);
    assert!(f.reads_source_card());
}

/// CR 400.7, 400.7e, 704.5d: `SOURCE_CARD` matches only the exact `ObjRef`
/// carried in `FilterCx::source_card` (incarnation included).
#[test]
fn source_card_compares_full_identity_against_source_card_ref() {
    let f = filter::compile_with(
        &not_the_source_card(),
        Site::Other,
        &Subtypes::default(),
        gx_prog::filter::needs::SOURCE_CARD,
    )
        .expect("the source's card compiles");
    // The source is the ability's object before the move; `source_card` is the
    // exact new object it became in the graveyard: same slot, next incarnation.
    let cx = FilterCx {
        controller: 0,
        source: obj(7, 3),
        attached: 0,
        source_card: obj(7, 4),
        ..FilterCx::default()
    };
    let moved = Candidate {
        obj: obj(7, 4),
        ..Candidate::default()
    };
    assert!(
        !gx_prog::filter::test(&f, &moved, &cx),
        "exact moved card: NE fails"
    );
    let other = Candidate {
        obj: obj(8, 4),
        ..Candidate::default()
    };
    assert!(
        gx_prog::filter::test(&f, &other, &cx),
        "another card: NE holds"
    );
    // The pre-move incarnation is not `source_card` (that is `atom::SOURCE`).
    let pre_move = Candidate {
        obj: obj(7, 3),
        ..Candidate::default()
    };
    assert!(
        gx_prog::filter::test(&f, &pre_move, &cx),
        "pre-move incarnation is not source_card: NE holds"
    );
    // When `source_card` is 0 (moved to hidden zone, ceased, or left), NE holds.
    let none_cx = FilterCx {
        source_card: 0,
        ..cx
    };
    assert!(
        gx_prog::filter::test(&f, &moved, &none_cx),
        "no tracked source_card: NE holds"
    );
}

/// Issue #1460 item 44 (CR 400.7, 400.7e, 704.5d): a later incarnation in the
/// same slot (a card that left and returned, or a token reusing a ceased
/// token's slot) is a different object and must NOT match `SOURCE_CARD`.
#[test]
fn source_card_rejects_different_incarnation_in_same_slot() {
    let f = filter::compile_with(
        &not_the_source_card(),
        Site::Other,
        &Subtypes::default(),
        gx_prog::filter::needs::SOURCE_CARD,
    )
        .expect("the source's card compiles");
    let cx = FilterCx {
        controller: 0,
        source: obj(7, 3),
        attached: 0,
        source_card: obj(7, 4),
        ..FilterCx::default()
    };
    let returned_or_reused = Candidate {
        obj: obj(7, 5),
        ..Candidate::default()
    };
    assert!(
        gx_prog::filter::test(&f, &returned_or_reused, &cx),
        "different incarnation in the same slot is a new object: NE must hold"
    );
}
