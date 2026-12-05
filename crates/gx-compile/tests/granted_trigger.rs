//! A static "<objects> have '<triggered ability>'" compiles (CR 113.10,
//! 613.1f): a layer-6 `GrantTrigger` part whose value indexes the granted
//! trigger's row, appended after the card's printed triggers (CR 113.7,
//! 603.3a). A granted activated ability and
//! a ninth trigger refuse by name; a leaves-the-battlefield trigger compiles
//! (CR 603.10a: the engine proves the look-back in
//! `gx-core/tests/granted_leaves_trigger.rs`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::Op;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::Cost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::spell::On;

fn gain() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
    }
}

fn attacks() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: gain(),
    }
}

fn grant(a: Ability) -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![Change::GrantAbility(Box::new(a))],
        cond: None,
    })
}

fn card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities,
        ..Card::default()
    }
}

#[test]
fn a_static_grant_of_a_trigger_compiles_after_the_printed_ones() {
    let r = compile(&card(vec![grant(attacks())]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.own_triggers, 0);
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Attacks);
    assert_eq!(r.statics.len(), 1);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(0));
    // Every per-trigger table lines up with the trigger list.
    assert_eq!(r.effects.triggers.len(), 1);
    assert_eq!(r.tokens.triggers.len(), 1);
}

#[test]
fn a_grant_after_a_printed_trigger_indexes_past_it() {
    let own = Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: gain(),
    };
    let r = compile(&card(vec![own, grant(attacks())]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.own_triggers, 1);
    assert_eq!(r.triggers.len(), 2);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantTrigger(1));
    assert_eq!(r.effects.triggers.len(), 2);
    assert_eq!(r.tokens.triggers.len(), 2);
}

#[test]
fn a_granted_activated_ability_refuses() {
    let a = Ability::Activated {
        cost: Cost::default(),
        limits: Limits::default(),
        body: Body::default(),
    };
    let e = compile(&card(vec![grant(a)]), &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:granted ability kind");
}

#[test]
fn a_granted_leaves_trigger_compiles() {
    let a = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: gain(),
    };
    let r = compile(&card(vec![grant(a)]), &Subtypes::default()).expect("compiles");
    assert_eq!(r.triggers.len(), 1);
    assert_eq!(r.triggers[0].on, On::Die);
}

#[test]
fn own_plus_granted_past_eight_refuses() {
    let mut abilities = vec![attacks(); 8];
    abilities.push(grant(attacks()));
    let e = compile(&card(abilities), &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:granted triggers");
}
