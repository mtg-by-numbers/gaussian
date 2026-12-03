//! Mana spent only on spells of one creature subtype (CR 106.6, 205.3): the
//! compile numbers a lone spell subtype `64 + k`, its place in the program's
//! `mana_subtypes` list, and writes that class into the `ADD_MANA` constant;
//! a repeated subtype keeps its place, and a new one takes the next.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, identity};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::CardType;
use gx_ir::mana::{ManaMore, Use};

/// An artifact with "`{T}`: add one {W}, spend it only to cast a spell of
/// `subtype`" (CR 106.6; the subtype-name-as-string form the front lowers).
fn well(subtype: Option<&str>) -> Card {
    let more = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::W, 1)],
        spell: Use::Any,
        ability: Use::None,
        spell_subtype: subtype.map(str::to_owned),
    }));
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![more],
            },
        }],
        ..Card::default()
    }
}

/// The restriction class of the first `ADD_MANA` constant of the card's first
/// ability (the key's low byte, `gx_state::event::mana::class`).
fn class(row: &gx_compile::layout::Row) -> u8 {
    let a = &row.abilities[0];
    a.words.first().copied().unwrap_or(0) as u8
}

/// CR 106.6, 205.3: the subtype's class is `64 + its place`, and the program
/// lists the subtype's id in that order; the same subtype again keeps its
/// place, a different one takes the next.
#[test]
fn a_spell_subtype_gets_a_class_past_the_card_types() {
    let st = Subtypes::default();
    let first = compile(&well(Some("Angel")), &st).expect("a lone subtype compiles");
    assert_eq!(class(&first), 64, "the first subtype is class 64");
    let again = compile(&well(Some("Angel")), &st).expect("the same subtype again compiles");
    assert_eq!(class(&again), 64, "one class per subtype, not per card");
    let next = compile(&well(Some("Soldier")), &st).expect("a second subtype compiles");
    assert_eq!(class(&next), 65, "the second subtype is class 65");
    let ids = st.mana_subtypes().expect("the subtype ids");
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], st.id("Angel").expect("Angel's id"));
    assert_eq!(ids[1], st.id("Soldier").expect("Soldier's id"));
    assert_ne!(ids[0], ids[1]);
    // The unit is still a fixed production of white: the identity reads it
    // (CR 903.4).
    assert_eq!(identity(&well(Some("Angel"))) & 1, 1, "W is bit 0");
}

/// CR 106.6a: a unit restricted to a spell subtype and to an ability carries
/// one class word, so a hand-built `ManaMore` with both refuses rather than
/// silently dropping the ability restriction (the front refuses it too).
#[test]
fn a_subtype_with_an_ability_restriction_refuses() {
    let st = Subtypes::default();
    let both = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::W, 1)],
        spell: Use::Any,
        ability: Use::Creature,
        spell_subtype: Some("Soldier".into()),
    }));
    let mut card = well(Some("Soldier"));
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![both];
    }
    assert_eq!(
        compile(&card, &st).err(),
        Some("compile:mana subtype with ability".to_owned())
    );
}

/// A card-type restriction keeps its coded class and adds no subtype to the
/// program's list (CR 106.6): only a lone subtype takes a class past 64.
#[test]
fn a_card_type_restriction_keeps_its_own_class() {
    let st = Subtypes::default();
    let creature_only = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::C, 2)],
        spell: Use::Creature,
        ability: Use::None,
        spell_subtype: None,
    }));
    let mut card = well(None);
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![creature_only];
    }
    let row = compile(&card, &st).expect("a card-type restriction compiles");
    assert_eq!(class(&row), 2 << 3);
    assert!(st.mana_subtypes().expect("the subtype ids").is_empty());
}

/// CR 106.6a: a subtype restriction beside a non-`Any` spell restriction
/// cannot drop the spell restriction, and `spell: None, ability: None` without
/// a subtype cannot compile to unrestricted class 0.
#[test]
fn mana_more_refuses_subtype_with_non_any_spell_and_none_none() {
    let st = Subtypes::default();

    let with_spell = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::W, 1)],
        spell: Use::Artifact,
        ability: Use::None,
        spell_subtype: Some("Angel".into()),
    }));
    let mut card = well(Some("Angel"));
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![with_spell];
    }
    assert!(
        compile(&card, &st).is_err(),
        "subtype + non-Any spell restriction must refuse"
    );

    let none_none = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::C, 1)],
        spell: Use::None,
        ability: Use::None,
        spell_subtype: None,
    }));
    let mut card = well(None);
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![none_none];
    }
    assert_eq!(
        compile(&card, &st).err(),
        Some("compile:mana no use".to_owned()),
        "None/None restriction must refuse instead of compiling to class 0"
    );
}
