//! Dethrone (CR 702.105a, 702.105b) compiles to one trigger row per instance:
//! `Attacks(this)` with the trigger-time condition `DEFENDER_MOST_LIFE`. The
//! card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;
use gx_prog::spell::{On, cond};

fn row(n: usize) -> gx_compile::layout::Row {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::Dethrone); n],
        ..Card::default()
    };
    compile(&card, &Subtypes::default()).expect("dethrone compiles")
}

#[test]
fn dethrone_is_an_attack_trigger_on_the_defenders_life() {
    let r = row(1);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert_eq!(r.triggers[0].cond.kind, cond::DEFENDER_MOST_LIFE);
}

#[test]
fn each_instance_triggers_separately() {
    assert_eq!(row(2).triggers.len(), 2);
}
