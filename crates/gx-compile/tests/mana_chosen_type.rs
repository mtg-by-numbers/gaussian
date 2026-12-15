//! Mana that pays only for creature spells of the creature type its source chose (CR 106.6,
//! 205.3m, 607.2d): the compile writes a word with the attribute `OF_TYPE` (and `OF_TYPE_ABILITY`
//! for an ability of a creature too) and the placeholder class byte 1, one mana ability per colour
//! for a choice of colour; a face that makes no creature-type choice as it enters refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::enter::{Choose, Entry};
use gx_ir::filter::CardType;
use gx_ir::mana::{ChosenUse, ManaMore, Use};

/// The class byte, type nibble and attribute nibble of a constant word's key.
fn parts(w: u32) -> (u8, u8, u8) {
    (w as u8, (w >> 8) as u8 & 15, (w >> 12) as u8 & 15)
}

fn more(mana: Mana, of: ChosenUse) -> Effect {
    Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(mana, 1)],
        spell: Use::Creature,
        ability: if of == ChosenUse::Spell { Use::None } else { Use::Creature },
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: Some(of),
        spell_prop: None,
    }))
}

/// A land that chooses `choice` as it enters and has "`{T}`: add `mana`, limited to the type".
fn land(mana: Mana, of: ChosenUse, choice: Option<Choose>) -> Card {
    let mut abilities = vec![Ability::Activated {
        cost: Cost { parts: vec![CostPart::Tap] },
        limits: Limits::default(),
        body: Body { targets: Vec::new(), effects: vec![more(mana, of)], ..Default::default() },
    }];
    if choice.is_some() {
        abilities.push(Ability::Enter(Box::new(Entry { choose: choice, ..Entry::default() })));
    }
    Card { types: vec![CardType::Land], abilities, ..Card::default() }
}

fn words(row: &Row) -> Vec<(u8, u8, u8)> {
    row.abilities.iter().flat_map(|a| a.words.iter().map(|&w| parts(w))).collect()
}

/// A fixed colourless unit: key class 1, `{C}` is type 5, attributes generic (2) and of-type (4),
/// and with the abilities of creatures also `OF_TYPE_ABILITY` (8).
#[test]
fn a_chosen_type_unit_has_the_of_type_attribute_and_the_placeholder_class() {
    let st = Subtypes::default();
    let spell = compile(&land(Mana::C, ChosenUse::Spell, Some(Choose::CreatureType)), &st);
    assert_eq!(words(&spell.expect("compiles")), [(1, 5, 2 | 4)]);
    let both = land(Mana::C, ChosenUse::SpellOrAbility, Some(Choose::CreatureType));
    assert_eq!(words(&compile(&both, &st).expect("compiles")), [(1, 5, 2 | 4 | 8)]);
}

/// An ability in any zone is `OF_TYPE_ABILITY` alone, without `OF_TYPE`: the wrong shape is a unit
/// of an ability on the battlefield only.
#[test]
fn an_ability_in_any_zone_is_the_ability_attribute_alone() {
    let mut c = land(Mana::C, ChosenUse::SpellOrAbility, Some(Choose::CreatureType));
    let Ability::Activated { body, .. } = &mut c.abilities[0] else { unreachable!() };
    let Effect::AddManaMore(m) = &mut body.effects[0] else { unreachable!() };
    m.ability_any_zone = true;
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(words(&row), [(1, 5, 2 | 8)]);
}

/// One mana of any colour is split into five abilities (CR 605.1a), each keeping the limit.
#[test]
fn any_colour_splits_into_five_abilities_that_keep_the_limit() {
    let row = compile(&land(Mana::Any, ChosenUse::SpellOrAbility, Some(Choose::CreatureType)), &Subtypes::default())
        .expect("compiles");
    assert_eq!(row.abilities.len(), 5);
    let w = words(&row);
    assert_eq!(w.iter().map(|x| x.1).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    assert!(w.iter().all(|&(c, _, a)| c == 1 && a == 2 | 4 | 8));
}

/// CR 614.12, 607.2d: a face with no creature-type choice as it enters never has the type: refused.
#[test]
fn a_face_without_the_entry_choice_refuses() {
    let st = Subtypes::default();
    let none = compile(&land(Mana::C, ChosenUse::Spell, None), &st);
    assert_eq!(none.err().as_deref(), Some("compile:mana chosen type without an entry choice"));
    let colour = compile(&land(Mana::C, ChosenUse::Spell, Some(Choose::Colour)), &st);
    assert_eq!(colour.err().as_deref(), Some("compile:mana chosen type without an entry choice"));
}
