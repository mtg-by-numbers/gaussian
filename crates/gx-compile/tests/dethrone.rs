//! Dethrone (CR 702.105a, 702.105b) compiles to one trigger row per instance:
//! `Attacks(this)` with the trigger-time condition `DEFENDER_MOST_LIFE`. The
//! card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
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

/// CR 508.3a, 508.1b, 506.2, 603.2: an attack trigger conditioned on the
/// attacked player's permanent count compiles to `Attacks(this)` with
/// `cond::DEFENDER_COUNT`.
#[test]
fn defender_count_compiles_to_attack_trigger_row() {
    let lands = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]),
    ]);
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                effects: vec![
                    Effect::Intervening(Cond::OnEvent(Box::new(Cond::DefenderCount(
                        lands,
                        Cmp::Ge,
                        Value::Fixed(8),
                    )))),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Body::default()
            },
        }],
        ..Card::default()
    };
    let r = compile(&card, &Subtypes::default()).expect("defender count compiles");
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert_eq!(r.triggers[0].cond.kind, cond::DEFENDER_COUNT);
    assert_eq!(r.triggers[0].cond.cmp, cmp::GE);
    assert_eq!(r.triggers[0].cond.value, 8);
}
