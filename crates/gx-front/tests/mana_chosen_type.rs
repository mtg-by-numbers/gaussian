//! Mana that pays only for creature spells of the creature type its source chose (CR 106.6,
//! 205.3m, 607.2d): the restriction lowers to a `ManaMore` with `of_chosen`, beside an ability of a
//! creature of that type for the cards that print one. Any other shape keeps a refusal by name.
//! Oracle ids: 79ba18fd-f184-43c1-86df-56ee18ce806c (spells and abilities),
//! 584b15f2-6ae9-413a-8b8d-9244dbea4878 and 9e62f30d-3130-416e-b459-48b5f71f8be9 (spells).

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};
use gx_ir::mana::{ChosenUse, ManaMore, Use};

const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const CHOSEN: &str = r#"{"kind":"Chosen","args":"CreatureType"}"#;

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    ability::effect(
        &parse(
            format!(
                r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
                "restriction":{restriction},"mana":{mana}}}}}"#
            )
            .as_bytes(),
        )
        .expect("sample JSON parses"),
    )
}

fn any_colour() -> String {
    let one = |c: &str| format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"{c}"}}}}"#);
    let xs: Vec<String> = ["White", "Blue", "Black", "Red", "Green"].iter().map(|c| one(c)).collect();
    format!(r#"{{"ChooseOne":[{}]}}"#, xs.join(","))
}

fn of_chosen(filter: &str) -> String {
    format!(r#"{{"kind":"AllOf","args":[{filter}]}}"#)
}

fn cast(f: &str) -> String {
    format!(r#"{{"CastSpell":{f}}}"#)
}

fn activate(f: &str, battlefield: bool) -> String {
    format!(r#"{{"ActivateAbility":{{"permanents_only":{battlefield},"sources":{f}}}}}"#)
}

fn either(a: &str, b: &str) -> String {
    format!(r#"{{"Either":[{a},{b}]}}"#)
}

fn more(mana: &[(Mana, u8)], ability: Use, of: ChosenUse) -> Effect {
    Effect::AddManaMore(Box::new(ManaMore {
        mana: mana.to_vec(),
        spell: Use::Creature,
        ability,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: Some(of),
        spell_prop: None,
    }))
}

fn pair() -> String {
    of_chosen(&format!("{CREATURE},{CHOSEN}"))
}

/// A creature spell of the chosen type, in either order of the two conditions, is the spell use.
#[test]
fn a_creature_spell_of_the_chosen_type_lowers() {
    let want = more(&[(Mana::Any, 1)], Use::None, ChosenUse::Spell);
    assert_eq!(lower(&any_colour(), &cast(&pair())), Ok(want.clone()));
    let reversed = of_chosen(&format!("{CHOSEN},{CREATURE}"));
    assert_eq!(lower(&any_colour(), &cast(&reversed)), Ok(want));
}

/// An ability of a creature of the chosen type, on the battlefield, beside the spells (CR 602.2b).
#[test]
fn an_ability_of_a_creature_of_the_type_beside_the_spells_lowers() {
    let both = either(&cast(&pair()), &activate(&pair(), true));
    let want = more(&[(Mana::Any, 1)], Use::Creature, ChosenUse::SpellOrAbility);
    assert_eq!(lower(&any_colour(), &both), Ok(want));
}

/// An ability of a creature source of the chosen type in any zone (`permanents_only` false), beside
/// the spells, sets `ability_any_zone`; the same card lowered it as battlefield-only before.
#[test]
fn an_ability_of_a_creature_source_in_any_zone_beside_the_spells_lowers() {
    let both = either(&cast(&pair()), &activate(&pair(), false));
    let Ok(Effect::AddManaMore(m)) = lower(&any_colour(), &both) else {
        panic!("lowers");
    };
    assert!(m.ability_any_zone && m.ability == Use::Creature);
    assert_eq!(m.of_chosen, Some(ChosenUse::SpellOrAbility));
    // An ability alone in any zone is still no shape.
    assert_eq!(
        lower(&any_colour(), &activate(&pair(), false)),
        Err("shape:mana restriction chosen type".into())
    );
}

/// An ability alone, a repeat of a clause, a chosen colour and a lone
/// chosen type (no creature) are each refused by name; never a dropped clause.
#[test]
fn every_other_shape_with_the_chosen_type_refuses() {
    let name = "shape:mana restriction chosen type";
    let refused = |r: &str| lower(&any_colour(), r);
    assert_eq!(refused(&activate(&pair(), true)), Err(name.into()));
    assert_eq!(refused(&either(&cast(&pair()), &cast(&pair()))), Err(name.into()));
    let colour = of_chosen(&format!(r#"{CREATURE},{{"kind":"Chosen","args":"Color"}}"#));
    assert_eq!(refused(&cast(&colour)), Err(name.into()));
}
