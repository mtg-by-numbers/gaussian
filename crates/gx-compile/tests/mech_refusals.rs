//! One cause, one refusal name for `gx_compile::mech::keyword` (CR 702.6a
//! equip, 702.67a fortify). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{MAX_ABILITIES, Row};
use gx_compile::mech::keyword;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

fn artifact(subtype: &str) -> Card {
    Card {
        types: vec![CardType::Artifact],
        subtypes: vec![subtype.to_owned()],
        ..Card::default()
    }
}

/// CR 702.67a: fortify on a card that is no Fortification.
#[test]
fn fortify_on_a_non_fortification_refuses_fortify_variant() {
    let e = keyword(
        Keyword::Fortify(ManaCost::default()),
        &artifact("Equipment"),
        &mut Row::default(),
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:fortify variant".to_owned()));
}

/// CR 702.6a: equip on a card that is no Equipment.
#[test]
fn equip_on_a_non_equipment_refuses_equip_variant() {
    let e = keyword(
        Keyword::Equip(ManaCost::default()),
        &artifact("Fortification"),
        &mut Row::default(),
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:equip variant".to_owned()));
}

/// CR 702.6a: a face already full refuses with the shared count name.
#[test]
fn a_full_face_refuses_ability_count() {
    let mut row = Row::default();
    row.abilities.resize_with(MAX_ABILITIES, Default::default);
    let e = keyword(
        Keyword::Equip(ManaCost::default()),
        &artifact("Equipment"),
        &mut row,
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:ability count".to_owned()));
}
