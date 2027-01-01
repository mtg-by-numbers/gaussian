//! Three more intervening "if" comparisons compile to a trigger-row test
//! (CR 603.4, 603.2): the source's own power against a number (the source
//! passes a power test, read as it last existed on a leaves trigger, CR
//! 603.10a), a count of objects against the counters of one kind on the source
//! (`cond::COUNT_VS_COUNTERS`, CR 122.1), and the source's defending player's
//! count of a kind against the controller's (`cond::COUNT_VS_DEFENDING`, CR
//! 506.2). A count of two or more attackers beside an intervening "if" is a
//! row of both (`cond::ALL_OF`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::spell::cond;

/// The row of "`event`, if `k`, you gain 1 life".
fn row_of(event: TriggerEvent, k: Cond) -> Result<gx_prog::spell::Cond, String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(k),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].cond)
}

fn dies() -> TriggerEvent {
    TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to: Zone::Graveyard,
        objects: Filter::SameObject(ObjRef::Source),
    }
}

fn attack_with_one() -> TriggerEvent {
    TriggerEvent::AttacksWith {
        players: PlayerSet::One(PlayerRef::You),
        attackers: Filter::Any,
        min: 1,
    }
}

/// The battlefield lands `who` controls.
fn lands(who: Relation) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![Filter::Type(CardType::Land), Filter::Controller(who)]),
        ]),
    }))
}

fn attackers() -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Attacking]),
    }))
}

fn counters() -> Value {
    Value::Expr(Box::new(Expr::CountersOn(
        Some(Counter::Lore),
        ObjRef::Source,
    )))
}

fn power() -> Value {
    Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)))
}

#[test]
fn the_sources_power_is_a_source_row() {
    let c = row_of(dies(), Cond::Compare(power(), Cmp::Ge, Value::Fixed(3))).expect("compiles");
    assert_eq!(c.kind, cond::SOURCE);
    let c = row_of(dies(), Cond::Compare(Value::Fixed(3), Cmp::Le, power())).expect("swapped");
    assert_eq!(c.kind, cond::SOURCE);
}

#[test]
fn attackers_against_the_sources_counters_is_a_counters_row() {
    let c = row_of(
        attack_with_one(),
        Cond::Compare(attackers(), Cmp::Gt, counters()),
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_COUNTERS, cmp::GT));
    assert_ne!(c.value, 0);
    let c = row_of(
        attack_with_one(),
        Cond::Compare(counters(), Cmp::Lt, attackers()),
    )
    .expect("the sides swap with their comparison");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_COUNTERS, cmp::GT));
}

#[test]
fn two_or_more_attackers_stand_beside_an_intervening_if() {
    let ev = TriggerEvent::AttacksWith {
        players: PlayerSet::One(PlayerRef::You),
        attackers: Filter::Any,
        min: 2,
    };
    let c = row_of(ev, Cond::Compare(attackers(), Cmp::Gt, counters())).expect("compiles");
    // CR 603.4: the count of the declaration and the "if" are the two members.
    assert_eq!(c.kind, cond::ALL_OF);
}

#[test]
fn the_defending_players_lands_against_yours_is_a_defending_row() {
    let attacks = TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source));
    let c = row_of(
        attacks.clone(),
        Cond::Compare(
            lands(Relation::DefendingPlayerOfSource),
            Cmp::Gt,
            lands(Relation::You),
        ),
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_DEFENDING, cmp::GT));
    let c = row_of(
        attacks,
        Cond::Compare(
            lands(Relation::You),
            Cmp::Le,
            lands(Relation::DefendingPlayerOfSource),
        ),
    )
    .expect("swapped");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_DEFENDING, cmp::GE));
}
