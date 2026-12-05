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
