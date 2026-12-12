//! Bushido (`gx_front::lower::mech::kw3::bushido`; CR 702.45a): "Bushido N"
//! lowers to two triggered abilities with one body, "whenever this creature
//! blocks" and "whenever this creature becomes blocked", each pumping it by
//! +N/+N until end of turn. A bushido amount that is not a positive constant
//! refuses by its mechanic name. The "becomes blocked" event lowers on its own
//! too (CR 509.3c).

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{Filter, ObjRef};
use gx_front::json::{Value, parse};
use gx_front::lower::ability::trigger_event;
use gx_front::lower::mech::kw3::bushido;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn node(amount: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":{amount},"cost":null,"filter":null,
            "mechanic":"Bushido"}}}}}}}}"#
    ))
}

/// The pump of a lowered bushido trigger's body.
fn pump(a: &Ability) -> (&TriggerEvent, Amount) {
    let Ability::Triggered { event, body } = a else {
        panic!("a triggered ability");
    };
    let [Effect::Continuous(c)] = body.effects.as_slice() else {
        panic!("one continuous effect");
    };
    let [Change::Pump { power, toughness }] = c.changes.as_slice() else {
        panic!("one pump");
    };
    assert_eq!(power, toughness);
    (event, *power)
}

/// CR 702.45a: bushido 2 is a "blocks" and a "becomes blocked" trigger,
/// each +2/+2 on the creature itself.
#[test]
fn bushido_is_two_triggers_with_one_pump() {
    let abs = bushido::abilities(&node(r#"{"kind":"Constant","args":2}"#))
        .expect("taken")
        .expect("lowers");
    let me = Filter::SameObject(ObjRef::Source);
    assert_eq!(abs.len(), 2);
    assert_eq!(
        pump(&abs[0]),
        (&TriggerEvent::Blocks(me.clone()), Amount::Fixed(2))
    );
    assert_eq!(
        pump(&abs[1]),
        (&TriggerEvent::BecomesBlocked(me), Amount::Fixed(2))
    );
}

/// Bushido X ("the number of attacking creatures") is engine work: it refuses
/// by name, and another mechanic is not this family's.
#[test]
fn bushido_x_refuses_and_others_pass_through() {
    let x = node(r#"{"kind":"AttackingCreatures","args":null}"#);
    assert_eq!(
        bushido::abilities(&x).expect("taken"),
        Err("engine:mechanic Bushido".to_owned())
    );
    let other = json(
        r#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"Mentor"}}"#,
    );
    assert!(bushido::abilities(&other).is_none());
}

/// CR 509.3c: "whenever this creature becomes blocked" lowers to its event.
#[test]
fn becomes_blocked_event_lowers() {
    let ev = json(
        r#"{"Object":{"event":"BecomesBlocked","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#,
    );
    assert_eq!(
        trigger_event(&ev),
        Ok(TriggerEvent::BecomesBlocked(Filter::SameObject(
            ObjRef::Source
        )))
    );
}

/// CR 508.3f, 509.3g: "whenever this creature attacks and isn't blocked"
/// lowers to its own event, not to the attack or the becomes-blocked one.
#[test]
fn attacks_and_is_not_blocked_event_lowers() {
    let ev = json(
        r#"{"Object":{"event":"AttacksAndIsNotBlocked","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#,
    );
    assert_eq!(
        trigger_event(&ev),
        Ok(TriggerEvent::AttacksUnblocked(Filter::SameObject(
            ObjRef::Source
        )))
    );
}
