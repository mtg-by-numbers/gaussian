//! Unearth (`gx_compile::cycling::unearth`; CR 702.84a, 113.6b): the keyword
//! compiles to one sorcery-speed ability row that works from its owner's
//! graveyard, whose routine returns the card, grants it haste and marks it
//! unearthed (`UNEARTH`), and whose effect table holds the haste grant. The
//! program serves it through the hand-ability mask with row zone 2.

gx_alloc::install!();

use gx_compile::cycling::{self, GRAVEYARD, HAND};
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::op::{Instr, Opcode};

/// A creature card with unearth `m` and nothing else.
fn card(m: ManaCost) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::Unearth(m))],
        ..Card::default()
    }
}

/// {1}{B}.
fn one_black() -> ManaCost {
    let mut m = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    m.pips[2] = 1;
    m
}

#[test]
fn unearth_is_a_sorcery_speed_graveyard_ability() {
    let row = layout::compile(&card(one_black()), &Subtypes::default()).expect("compiles");
    let [a] = row.abilities.as_slice() else {
        panic!("one ability row");
    };
    assert_eq!(a.zone, GRAVEYARD);
    assert!(a.sorcery, "activate only as a sorcery (CR 702.84a)");
    assert!(!a.mana);
    assert!(a.targets.is_empty());
    assert_eq!(a.cost[2], 1);
    assert_eq!(a.cost[gx_prog::spell::GENERIC], 1);
    let ops: Vec<Opcode> = a
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect();
    let at = |op| ops.iter().position(|&o| o == op);
    let put = at(Opcode::PutOntoBattlefield).expect("returns the card");
    let haste = at(Opcode::AddEffect).expect("grants haste");
    let mark = at(Opcode::Unearth).expect("marks it unearthed");
    assert!(put < haste && haste < mark, "{ops:?}");
    let [table] = row.effects.abilities.as_slice() else {
        panic!("one effect table, row-aligned");
    };
    assert_eq!(table.len(), 1, "the haste grant");
    assert_eq!(cycling::hand_mask(&row.abilities), 0b1);
    assert!(cycling::graveyard_any(&row.abilities));
}

#[test]
fn a_hand_ability_is_not_a_graveyard_one() {
    assert_ne!(HAND, GRAVEYARD);
    let row = layout::compile(&card(one_black()), &Subtypes::default()).expect("compiles");
    let mut hand = row.abilities.clone();
    for a in &mut hand {
        a.zone = HAND | cycling::CYCLING;
    }
    assert!(!cycling::graveyard_any(&hand));
    // CR 702.29b: only a row with the cycling bit is a printed cycling.
    assert_eq!(cycling::printed_mask(&hand), 1);
    assert_eq!(cycling::printed_mask(&row.abilities), 0);
}

#[test]
fn unearth_with_x_refuses() {
    let m = ManaCost {
        x: 1,
        ..one_black()
    };
    assert_eq!(
        layout::compile(&card(m), &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:unearth cost")
    );
}

/// A creature card with madness `m` and nothing else.
fn mad(m: ManaCost) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::Madness(m))],
        ..Card::default()
    }
}

/// CR 702.35a, 702.35b: madness is the discard replacement of the card
/// itself wherever it is, and the cost its trigger casts for; no ability row.
#[test]
fn madness_is_a_discard_replacement_and_a_cost() {
    use gx_compile::cycling::madness;
    use gx_compile::replace::{filter, kind};
    let row = layout::compile(&mad(one_black()), &Subtypes::default()).expect("compiles");
    assert!(row.abilities.is_empty());
    let m = row.madness.expect("the madness cost");
    assert_eq!(m[2], 1);
    assert_eq!(m[gx_prog::spell::GENERIC], 1);
    let [d] = row.repl.as_slice() else {
        panic!("one replacement definition");
    };
    assert_eq!(d.kind, kind::ZONE_MOVE);
    assert_eq!(d.zq, madness::TO_GRAVEYARD);
    assert_eq!(d.qualifier, madness::DISCARDED);
    assert_eq!(d.affected, filter::SELF_ANYWHERE);
    assert_eq!(d.routine >> 12, u16::from(madness::MADNESS));
}

#[test]
fn madness_with_x_compiles_and_feeds_alt_branch() {
    use gx_ir::effect::{Body, Effect};
    use gx_ir::filter::{PlayerRef, PlayerSet};
    use gx_ir::flow::Cond;
    use gx_ir::value::Value;
    let m = ManaCost {
        x: 1,
        ..one_black()
    };
    let card = Card {
        types: vec![CardType::Sorcery],
        cost: Some(one_black()),
        abilities: vec![
            Ability::Keyword(Keyword::Madness(m)),
            Ability::Spell(Body {
                effects: vec![Effect::If {
                    cond: Cond::AltCostPaid,
                    then: vec![Effect::GainLife(
                        PlayerSet::One(PlayerRef::You),
                        Value::X,
                    )],
                    otherwise: vec![Effect::GainLife(
                        PlayerSet::One(PlayerRef::You),
                        Value::Fixed(3),
                    )],
                }],
                ..Body::default()
            }),
        ],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("madness {X} compiles");
    assert_eq!(row.x, 0);
    assert_eq!(row.madness_x, 1);
    assert_eq!(row.madness, Some([0, 0, 1, 0, 0, 0, 0, 1]));
}

#[test]
fn madness_with_flex_pip_refuses() {
    use gx_ir::cost::{FlexList, FlexPip};
    use gx_ir::filter::Colour;
    let mut flex = FlexList::EMPTY;
    flex.push(FlexPip::Phyrexian(Colour::B));
    let m = ManaCost {
        flex,
        ..one_black()
    };
    assert_eq!(
        layout::compile(&mad(m), &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:madness cost")
    );
}

/// CR 702.141a, 113.10a, 202.1a: static granting encore equal to mana cost.
#[test]
#[rustfmt::skip]
fn granted_encore_static_compiles_to_player_rule() {
    use gx_ir::{change::Change::GrantAbility, filter::{Filter::{AllOf, Type}, ObjSet::Zone, PlayerRef::You, PlayerSet::One, Zone::Graveyard}, statics::{Scope::Objects, StaticAbility}};
    let st = StaticAbility {
        scope: Objects(Zone { zone: Graveyard, players: Some(One(You)), filter: AllOf(vec![Type(CardType::Artifact), Type(CardType::Creature)]) }),
        changes: vec![GrantAbility(Box::new(Ability::Keyword(Keyword::EncoreOwnCost)))],
        cond: None,
    };
    let row = layout::compile(&Card { types: vec![CardType::Creature], abilities: vec![Ability::Static(st)], ..Card::default() }, &Subtypes::default()).expect("granted encore compiles");
    assert_eq!(row.player_rules.len(), 1);
    assert_eq!(row.player_rules[0].kind, gx_prog::player_rule::kind::ENCORE_GRAVE);
}
