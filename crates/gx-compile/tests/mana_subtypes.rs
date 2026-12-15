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
use gx_ir::keyword::Keyword;
use gx_ir::mana::{ManaMore, ManaRider, RiderUntil, Use};

/// An artifact with "`{T}`: add one {W}, spend it only to cast a spell of
/// `subtype`" (CR 106.6; the subtype-name-as-string form the front lowers).
fn well(subtype: Option<&str>) -> Card {
    let more = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::W, 1)],
        spell: Use::Any,
        ability: Use::None,
        spell_subtype: subtype.map(str::to_owned),
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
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
                ..Default::default()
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
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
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
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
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
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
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
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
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

/// CR 106.1, 605.1a, 106.6, 205.3: one mana of any colour for a creature
/// spell of one subtype compiles to one mana ability per colour, W U B R G,
/// each unit of one class: a place of its own in the program's list (not the
/// place of any spell of the subtype), flagged a creature spell. "Any colour"
/// prints no symbol, so the identity reads none (CR 903.4).
#[test]
fn any_colour_for_a_creature_spell_of_a_subtype_splits_per_colour() {
    let st = Subtypes::default();
    let any = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::Any, 1)],
        spell: Use::Creature,
        ability: Use::None,
        spell_subtype: Some("Dragon".into()),
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
    }));
    let mut card = well(Some("Dragon"));
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![any];
    }
    let plain = compile(&well(Some("Dragon")), &st).expect("any Dragon spell compiles");
    assert_eq!(class(&plain), 64);
    let row = compile(&card, &st).expect("any colour for a Dragon creature spell compiles");
    assert_eq!(row.abilities.len(), 5, "one ability per colour");
    for (i, a) in row.abilities.iter().enumerate() {
        let w = a.words.first().copied().unwrap_or(0);
        assert_eq!(w as u8, 65, "a class of its own");
        assert_eq!(
            (w >> 8) as u8 & 0xf,
            i as u8,
            "colour {i} in W U B R G order"
        );
        assert!(a.mana, "each is a mana ability (CR 605.1a)");
    }
    let ids = st.mana_subtypes().expect("the subtype ids");
    let dragon = st.id("Dragon").expect("Dragon's id");
    assert_eq!(ids, [dragon, dragon | gx_prog::spell::MANA_SUB_CREATURE]);
    assert_eq!(identity(&card), 0, "any colour prints no symbol");
}

/// One mana of any colour left outside a mana ability (here beside a
/// target, CR 605.1a) is not split, and refuses by name.
#[test]
fn any_colour_outside_a_mana_ability_refuses() {
    let st = Subtypes::default();
    let any = Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::Any, 1)],
        spell: Use::Creature,
        ability: Use::None,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
    }));
    let mut card = well(None);
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![Effect::May(vec![any])];
    }
    assert!(compile(&card, &st).is_err());
}

/// CR 106.6, 205.3: a subtype that also pays its sources' abilities is a class
/// of its own (`64 + k`), its list entry flagged `MANA_SUB_ABILITY`; a different
/// subtype in the two halves refuses.
#[test]
fn a_subtype_that_pays_abilities_is_its_own_flagged_class() {
    let st = Subtypes::default();
    let with = |spell: &str, ability: &str| {
        let mut card = well(Some(spell));
        if let Ability::Activated { body, .. } = &mut card.abilities[0] {
            body.effects = vec![Effect::AddManaMore(Box::new(ManaMore {
                mana: vec![(Mana::W, 1)],
                spell: Use::Any,
                ability: Use::None,
                spell_subtype: Some(spell.into()),
                ability_subtype: Some(ability.into()),
                ability_any_zone: false,
                prohibition: false,
                of_chosen: None,
                spell_prop: None,
            }))];
        }
        card
    };
    let spells = compile(&well(Some("Angel")), &st).expect("spells only");
    assert_eq!(class(&spells), 64);
    let both = compile(&with("Angel", "Angel"), &st).expect("spells and abilities");
    assert_eq!(class(&both), 65, "a place of its own");
    let again = compile(&with("Angel", "Angel"), &st).expect("again");
    assert_eq!(class(&again), 65);
    let ids = st.mana_subtypes().expect("the subtype ids");
    let angel = st.id("Angel").expect("Angel's id");
    assert_eq!(ids, [angel, angel | gx_prog::spell::MANA_SUB_ABILITY]);
    assert_eq!(
        compile(&with("Angel", "Soldier"), &st).err(),
        Some("compile:mana ability subtype".to_owned())
    );
}

/// A rider of `keyword`, red, for creature spells of `sub`, until `until`.
fn rider(keyword: Keyword, sub: Option<&str>, until: RiderUntil) -> Effect {
    Effect::AddManaRider(Box::new(ManaRider {
        mana: vec![(Mana::R, 1)],
        spell: Use::Creature,
        spell_subtype: sub.map(str::to_owned),
        keyword,
        until,
    }))
}

fn with_rider(e: Effect) -> gx_ir::card::Card {
    let mut card = well(None);
    if let Ability::Activated { body, .. } = &mut card.abilities[0] {
        body.effects = vec![e];
    }
    card
}

/// CR 106.6, 702.10, 611.2a, 903.4: `Effect::AddManaRider` compiles to a unit whose class
/// is a haste row of the program's table (one row for each distinct subtype and end, the
/// face keeps it with its grant, no trigger); its printed mana symbol counts for colour
/// identity; any keyword but haste refuses by name.
#[test]
fn add_mana_rider_compiles_a_haste_row_and_counts_for_identity() {
    use gx_prog::mana_rider as table;
    let st = Subtypes::default();
    let eot = with_rider(rider(Keyword::Haste, None, RiderUntil::EndOfTurn));
    let row = compile(&eot, &st).expect("compiles");
    assert_eq!(row.abilities[0].words[0] as u8, table::class(0));
    let r = &row.riders[0];
    assert_eq!(
        (r.row, r.test, r.arg, r.grant, r.trigger),
        (0, table::ANY_CREATURE, 0, table::HASTE_EOT, None)
    );
    let sub = with_rider(rider(Keyword::Haste, Some("Dragon"), RiderUntil::Indefinite));
    let row = compile(&sub, &st).expect("compiles");
    let r = &row.riders[0];
    let dragon = st.id("Dragon").unwrap();
    assert_eq!(
        (r.row, r.test, r.arg, r.grant, r.trigger),
        (1, table::CREATURE_SUBTYPE, dragon, table::HASTE_INDEF, None)
    );
    let again = compile(&eot, &st).expect("again");
    assert_eq!(again.abilities[0].words[0] as u8, table::class(0), "one row each");
    assert_eq!(identity(&eot), 1 << 3, "R is bit 3");
    let flying = with_rider(rider(Keyword::Flying, None, RiderUntil::EndOfTurn));
    assert_eq!(
        compile(&flying, &st).err(),
        Some("compile:mana rider keyword".to_owned())
    );
}

/// An artifact with "`{T}`: add one {C}, spend it only to cast an artifact spell
/// or activate an ability of an artifact", the abilities of sources in any zone
/// when `any_zone` (CR 106.6, 109.2c, 602.2b).
fn barge(any_zone: bool) -> Card {
    let mut c = well(None);
    let Ability::Activated { body, .. } = &mut c.abilities[0] else {
        unreachable!()
    };
    body.effects = vec![Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::C, 1)],
        spell: Use::Artifact,
        ability: Use::Artifact,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: any_zone,
        prohibition: false,
        of_chosen: None,
        spell_prop: None,
    }))];
    c
}

/// CR 106.6, 109.2c: an any-zone card-type pair takes a place of its own in the
/// list, a pair entry holding its coded pair; the battlefield's pair keeps its
/// coded class and takes none, and two that differ only in zone are two classes.
#[test]
fn a_card_type_pair_of_any_zone_sources_takes_a_flagged_place() {
    use gx_prog::spell::{MANA_SUB_ANY_ZONE, MANA_SUB_PAIR};
    let st = Subtypes::default();
    let bf = compile(&barge(false), &st).expect("battlefield pair");
    assert_eq!(class(&bf), 0b011_011, "the coded pair");
    let any = compile(&barge(true), &st).expect("any-zone pair");
    assert_eq!(class(&any), 64, "a place of its own");
    assert_eq!(
        compile(&barge(true), &st).map(|r| class(&r)),
        Ok(64),
        "the same pair keeps its place"
    );
    assert_eq!(
        st.mana_subtypes().unwrap(),
        vec![0b011_011 | MANA_SUB_PAIR | MANA_SUB_ANY_ZONE]
    );
}

/// CR 106.6, 205.3, 109.2c: a subtype entry that also pays sources' abilities of
/// any zone is its own place, flagged beside the battlefield's; a flag with no
/// card-type or subtype ability use refuses.
#[test]
fn a_subtype_ability_entry_of_any_zone_is_its_own_place() {
    use gx_prog::spell::{MANA_SUB_ABILITY, MANA_SUB_ANY_ZONE};
    let st = Subtypes::default();
    let a = st.mana_class("Angel", false, true, false).unwrap();
    let b = st.mana_class("Angel", false, true, true).unwrap();
    assert_eq!((a, b), (64, 65));
    let id = st.id("Angel").unwrap();
    assert_eq!(
        st.mana_subtypes().unwrap(),
        vec![id | MANA_SUB_ABILITY, id | MANA_SUB_ABILITY | MANA_SUB_ANY_ZONE]
    );
    let mut none = barge(true);
    let Ability::Activated { body, .. } = &mut none.abilities[0] else {
        unreachable!()
    };
    let Effect::AddManaMore(m) = &mut body.effects[0] else {
        unreachable!()
    };
    m.ability = Use::Any;
    assert_eq!(
        compile(&none, &Subtypes::default()).err(),
        Some("compile:mana any zone with no ability use".to_owned())
    );
}

/// An artifact with "`{T}`: add one {C}, which can't be spent to cast a spell outside `spell`'s
/// use", the shape a prohibition lowers to (CR 106.6, 118.12).
fn ban(spell: Use, change: impl FnOnce(&mut ManaMore)) -> Card {
    let mut c = well(None);
    let Ability::Activated { body, .. } = &mut c.abilities[0] else {
        unreachable!()
    };
    let mut m = ManaMore {
        mana: vec![(Mana::C, 1)],
        spell,
        ability: Use::Any,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: true,
        of_chosen: None,
        spell_prop: None,
    };
    change(&mut m);
    body.effects = vec![Effect::AddManaMore(Box::new(m))];
    c
}

/// CR 106.6, 118.12: a prohibition takes a place of its own in the list, a pair entry flagged
/// `MANA_SUB_PROHIBIT` whose low bits are the use it still pays; the same one keeps its place and
/// a different use takes the next. An "only" restriction of the same use has no such entry.
#[test]
fn a_prohibition_takes_a_flagged_place() {
    use gx_prog::spell::{MANA_SUB_PAIR, MANA_SUB_PROHIBIT};
    let st = Subtypes::default();
    let art = compile(&ban(Use::Artifact, |_| {}), &st).expect("a prohibition compiles");
    assert_eq!(class(&art), 64);
    let again = compile(&ban(Use::Artifact, |_| {}), &st).expect("again");
    assert_eq!(class(&again), 64, "one place for the same prohibition");
    let cre = compile(&ban(Use::Creature, |_| {}), &st).expect("another use");
    assert_eq!(class(&cre), 65);
    let flag = MANA_SUB_PAIR | MANA_SUB_PROHIBIT;
    assert_eq!(
        st.mana_subtypes().unwrap(),
        vec![Use::Artifact.code() as u16 | flag, Use::Creature.code() as u16 | flag]
    );
}

/// A prohibition that is not one this class can carry refuses by name.
#[test]
fn a_prohibition_that_carries_more_refuses() {
    let refused = Some("compile:mana prohibition".to_owned());
    let st = Subtypes::default();
    let any = ban(Use::Any, |_| {});
    assert_eq!(compile(&any, &st).err(), refused);
    let narrow = ban(Use::Artifact, |m| m.ability = Use::Artifact);
    assert_eq!(compile(&narrow, &st).err(), refused);
    assert!(st.mana_subtypes().unwrap().is_empty());
}

/// An artifact with "`{T}`: add one {C}, spend it only to cast a spell with `p`" (CR 106.6).
fn with_prop(p: gx_ir::mana::SpellProp, change: impl FnOnce(&mut ManaMore)) -> Card {
    ban(Use::Any, |m| {
        (m.prohibition, m.ability, m.spell_prop) = (false, Use::None, Some(p));
        change(m);
    })
}

/// CR 106.6, 105.2: a spell property takes a place of its own in the list, a pair entry flagged
/// `MANA_SUB_PROP` whose low bits are the property's code; the same one keeps its place.
#[test]
fn a_spell_property_takes_a_flagged_place() {
    use gx_ir::mana::SpellProp;
    use gx_prog::spell::{MANA_SUB_PAIR, MANA_SUB_PROP};
    let st = Subtypes::default();
    let none = compile(&with_prop(SpellProp::Colourless, |_| {}), &st).expect("compiles");
    assert_eq!(class(&none), 64);
    let again = compile(&with_prop(SpellProp::Colourless, |_| {}), &st).expect("again");
    assert_eq!(class(&again), 64, "one place for the same property");
    let devoid = compile(&with_prop(SpellProp::Devoid, |_| {}), &st).expect("another");
    assert_eq!(class(&devoid), 65);
    let flag = MANA_SUB_PAIR | MANA_SUB_PROP;
    assert_eq!(
        st.mana_subtypes().unwrap(),
        vec![SpellProp::Colourless.code() as u16 | flag, SpellProp::Devoid.code() as u16 | flag]
    );
}

/// A property beside any other use, subtype or zone flag refuses by name.
#[test]
fn a_spell_property_that_carries_more_refuses() {
    use gx_ir::mana::SpellProp;
    let refused = Some("compile:mana spell property".to_owned());
    let st = Subtypes::default();
    let ability = with_prop(SpellProp::Colourless, |m| m.ability = Use::Artifact);
    assert_eq!(compile(&ability, &st).err(), refused);
    let narrow = with_prop(SpellProp::Colourless, |m| m.spell = Use::Creature);
    assert_eq!(compile(&narrow, &st).err(), refused);
    assert!(st.mana_subtypes().unwrap().is_empty());
}
