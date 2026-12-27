//! Mana that makes a trigger when it is spent (CR 106.6, 603.7a): the compile gives
//! the production a rider class (`0x80 | row`), compiles the trigger as one of the
//! face's granted rows and records the row and the trigger's index (`Row::riders`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::mana::{ManaWhenSpent, SpentOn};
use gx_ir::value::Value;
use gx_prog::mana_rider as table;

/// An artifact with a mana ability: add {G}, and gain `life` when it is spent on a Dragon creature spell.
fn stone(life: i32) -> Card {
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(life));
    let body = |effects| Body {
        effects,
        ..Body::default()
    };
    let rider = Effect::AddManaWhenSpent(Box::new(ManaWhenSpent {
        mana: vec![(Mana::G, 1)],
        spells: SpentOn::CreatureSubtype("Dragon".into()),
        body: body(vec![gain]),
        identity: false,
    }));
    let cost = Cost {
        parts: vec![CostPart::Tap],
    };
    let ability = Ability::Activated {
        cost,
        limits: Limits::default(),
        body: body(vec![rider]),
    };
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![ability],
        ..Card::default()
    }
}

/// The unit's class is a rider row; the face records the row, its test and its
/// granted trigger; the same rider shares its row, another takes the next, and a
/// 127th refuses by name (the row is 7 bits, and two rows are the persisting units').
#[test]
fn a_rider_gets_a_row_and_a_granted_trigger() {
    let st = Subtypes::default();
    let row = compile(&stone(2), &st).expect("compiles");
    let class = |r: &gx_compile::layout::Row| r.abilities[0].words[0] as u8;
    assert_eq!(class(&row), table::class(0));
    let r = &row.riders[0];
    assert_eq!(
        (r.row, r.test, r.arg, r.grant, r.trigger),
        (0, table::CREATURE_SUBTYPE, st.id("Dragon").unwrap(), table::NO_GRANT, Some(0))
    );
    assert_eq!((row.triggers.len(), row.own_triggers), (1, 0));
    assert_eq!(class(&compile(&stone(2), &st).expect("again")), 0x80);
    assert_eq!(class(&compile(&stone(3), &st).expect("next")), 0x81);
    (4..128).for_each(|n| drop(compile(&stone(n), &st).expect("a row")));
    assert_eq!(
        compile(&stone(128), &st).err(),
        Some("compile:mana riders".to_owned())
    );
}

/// The rider for a type shared with a commander is a row whose test reads the
/// commanders, with no subtype (CR 903.3, 205.3m).
#[test]
fn a_rider_for_a_commander_type_is_its_own_test() {
    let mut card = stone(2);
    let Ability::Activated { body, .. } = &mut card.abilities[0] else {
        unreachable!()
    };
    let Effect::AddManaWhenSpent(w) = &mut body.effects[0] else {
        unreachable!()
    };
    w.spells = SpentOn::SharesCommanderType;
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let r = &row.riders[0];
    assert_eq!((r.test, r.arg, r.grant), (table::SHARES_COMMANDER_TYPE, 0, table::NO_GRANT));
}

/// The rider for a spell of a mana value or more is a row of its own whose operand is
/// the value (CR 106.6, 202.3); two values are two rows.
#[test]
fn a_rider_for_a_mana_value_is_its_own_test_with_the_value() {
    let with = |n: u8| {
        let mut card = stone(2);
        let Ability::Activated { body, .. } = &mut card.abilities[0] else {
            unreachable!()
        };
        let Effect::AddManaWhenSpent(w) = &mut body.effects[0] else {
            unreachable!()
        };
        w.spells = SpentOn::ManaValueAtLeast(n);
        card
    };
    let row = compile(&with(6), &Subtypes::default()).expect("compiles");
    let r = &row.riders[0];
    assert_eq!((r.test, r.arg, r.grant), (table::MANA_VALUE_AT_LEAST, 6, table::NO_GRANT));
}

/// One mana of the commander's identity with a rider (CR 106.1, 903.4f): one ability
/// for each colour, each limited to that colour's bit and sharing the one rider row, and
/// the one that adds no mana.
#[test]
fn identity_mana_with_a_rider_is_an_ability_for_each_colour() {
    let mut card = stone(2);
    let Ability::Activated { body, .. } = &mut card.abilities[0] else {
        unreachable!()
    };
    let Effect::AddManaWhenSpent(w) = &mut body.effects[0] else {
        unreachable!()
    };
    (w.mana, w.identity) = (vec![(Mana::Any, 1)], true);
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let bits: Vec<u8> = row.abilities.iter().map(|a| a.identity).collect();
    // The last adds nothing, for an identity with no colour (CR 106.5): no rider on it.
    assert_eq!(bits, [1, 2, 4, 8, 16, gx_prog::spell::IDENTITY_NONE]);
    assert!(row.abilities.iter().take(5).all(|a| a.words[0] as u8 == table::class(0)));
    assert_eq!(row.riders.len(), 1);
}
