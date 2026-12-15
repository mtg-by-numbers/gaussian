//! Increment (`gx_front::lower::mech::kw3::trig`; CR 702.191a): "Increment"
//! lowers to one cast trigger of its controller's with an intervening test of
//! the mana spent against the source's power or toughness, and one +1/+1
//! counter on the source. A costed or counted increment refuses by name.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::flow::Cond;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn node(amount: &str) -> Value {
    parse(
        format!(
            r#"{{"kind":"Mechanic","args":{{"amount":{amount},"cost":null,"filter":null,
            "mechanic":"Increment"}}}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

/// CR 702.191a, 603.4: a cast trigger, an `Any` of two mana tests as its
/// intervening "if", and the counter.
#[test]
fn increment_is_a_cast_trigger_with_an_intervening_mana_test() {
    let a = mech::ability(&node("null")).expect("taken").expect("lowers");
    let Ability::Triggered { event, body } = a else {
        panic!("a triggered ability");
    };
    assert!(matches!(event, TriggerEvent::Cast { .. }));
    let [Effect::Intervening(Cond::Any(over)), Effect::If { then, .. }] = body.effects.as_slice()
    else {
        panic!("an intervening test, then the guarded counter");
    };
    assert_eq!(over.len(), 2, "power and toughness");
    assert!(matches!(then.as_slice(), [Effect::AddCounters { .. }]));
}

/// "Increment N" is not a printed form: it refuses by name.
#[test]
fn increment_with_an_amount_refuses() {
    let a = mech::ability(&node(r#"{"kind":"Constant","args":2}"#)).expect("taken");
    assert_eq!(a.err(), Some("engine:mechanic Increment".to_owned()));
}
