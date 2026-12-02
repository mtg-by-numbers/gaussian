//! Compilation of `Keyword::Morph` and `Keyword::Disguise` into `Mech::morph`
//! (CR 702.37a, 702.168a, 708.4, 903.4). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::{FlexPip, ManaCost};
use gx_ir::filter::{CardType, Colour};
use gx_ir::keyword::Keyword;

fn mana(pips: [u8; 6], generic: u8) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

fn creature(cost: ManaCost, abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        subtypes: vec!["Beast".to_owned()],
        cost: Some(cost),
        pt: Some((3, 3)),
        abilities,
        ..Card::default()
    }
}

/// CR 702.37a, 708.4: a creature card with `Keyword::Morph({2}{G})` compiles
/// with `mech.morph == Some(({2}{G} pips, false))` and all other row fields
/// equal to the same card without the keyword.
#[test]
fn morph_creature_sets_mech_morph_and_preserves_other_row_fields() {
    let st = Subtypes::default();
    let cast_cost = mana([0, 0, 0, 0, 1, 0], 3);
    let morph_cost = mana([0, 0, 0, 0, 1, 0], 2);

    let without = compile(&creature(cast_cost, vec![]), &st).expect("plain creature compiles");
    let mut with = compile(
        &creature(
            cast_cost,
            vec![Ability::Keyword(Keyword::Morph(morph_cost))],
        ),
        &st,
    )
    .expect("morph creature compiles");

    assert_eq!(with.mech.morph, Some(([0, 0, 0, 0, 1, 0, 0, 2], false)));
    assert_eq!(without.mech.morph, None);
    with.mech.morph = None;
    assert_eq!(format!("{with:?}"), format!("{without:?}"));
}

/// CR 702.168a, 708.4: a creature card with `Keyword::Disguise({1}{R})` sets
/// `mech.morph == Some(({1}{R} pips, true))`.
#[test]
fn disguise_creature_sets_disguise_flag() {
    let st = Subtypes::default();
    let cast_cost = mana([0, 0, 0, 1, 0, 0], 2);
    let disguise_cost = mana([0, 0, 0, 1, 0, 0], 1);

    let row = compile(
        &creature(
            cast_cost,
            vec![Ability::Keyword(Keyword::Disguise(disguise_cost))],
        ),
        &st,
    )
    .expect("disguise creature compiles");
    assert_eq!(row.mech.morph, Some(([0, 0, 0, 1, 0, 0, 0, 1], true)));
}

/// CR 903.4: a morph or disguise cost appears in rules text, so its coloured
/// mana symbols count toward the card's colour identity.
#[test]
fn morph_and_disguise_costs_contribute_to_colour_identity() {
    let morph_card = creature(
        mana([0; 6], 4),
        vec![Ability::Keyword(Keyword::Morph(mana(
            [0, 0, 0, 0, 1, 0],
            2,
        )))],
    );
    assert_eq!(identity(&morph_card), 0b1_0000, "G from the morph cost");

    let disguise_card = creature(
        mana([0; 6], 3),
        vec![Ability::Keyword(Keyword::Disguise(mana(
            [0, 0, 0, 1, 0, 0],
            1,
        )))],
    );
    assert_eq!(
        identity(&disguise_card),
        0b0_1000,
        "R from the disguise cost"
    );
}

/// CR 702.37a, 702.168a: a noncreature card with `Morph` or `Disguise` refuses
/// `engine:morph variant`.
#[test]
fn noncreature_with_morph_or_disguise_refuses_morph_variant() {
    let st = Subtypes::default();
    let morph_enchantment = Card {
        types: vec![CardType::Enchantment],
        cost: Some(mana([1, 0, 0, 0, 0, 0], 1)),
        abilities: vec![Ability::Keyword(Keyword::Morph(mana(
            [1, 0, 0, 0, 0, 0],
            1,
        )))],
        ..Card::default()
    };
    assert_eq!(
        compile(&morph_enchantment, &st).unwrap_err(),
        "engine:morph variant"
    );

    let disguise_artifact = Card {
        types: vec![CardType::Artifact],
        cost: Some(mana([0; 6], 2)),
        abilities: vec![Ability::Keyword(Keyword::Disguise(mana([0; 6], 2)))],
        ..Card::default()
    };
    assert_eq!(
        compile(&disguise_artifact, &st).unwrap_err(),
        "engine:morph variant"
    );
}

/// CR 702.168a: a flex pip in a morph/disguise cost refuses instead of being
/// dropped from `Pips`, and two face-down keywords on one face refuse
/// `engine:morph variant`.
#[test]
fn morph_flex_pip_and_duplicate_refuse() {
    let st = Subtypes::default();
    let mut hybrid = ManaCost::default();
    assert!(hybrid.flex.push(FlexPip::Hybrid(Colour::R, Colour::W)));
    let c_flex = creature(
        mana([0; 6], 2),
        vec![Ability::Keyword(Keyword::Disguise(hybrid))],
    );
    assert_eq!(
        compile(&c_flex, &st).unwrap_err(),
        "engine:flex pip in ability cost"
    );

    let c_both = creature(
        mana([0; 6], 2),
        vec![
            Ability::Keyword(Keyword::Morph(mana([0; 6], 2))),
            Ability::Keyword(Keyword::Disguise(mana([0; 6], 3))),
        ],
    );
    assert_eq!(compile(&c_both, &st).unwrap_err(), "engine:morph variant");
}
