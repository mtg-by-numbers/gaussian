//! "If it's a creature, it enters with a +1/+1 counter on it" of the effect that puts a permanent onto the
//! battlefield (CR 614.1c, 614.12): the arrival's `When` states lower to one `Effect::EntersWhen` each behind
//! the plain put, and an entry that says anything else refuses. Also "with flying" beside the counters of a
//! kicked creature (CR 702.33d). The bodies are invented, no card text.

gx_alloc::install!();

use gx_front::ir::effect::{Counter, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::enter::EntersWhen;

/// The effects of the body whose one instruction is `op`.
fn put_effects(op: &Value) -> Result<Vec<Effect>, String> {
    let one = Value::Obj(vec![
        ("operation".into(), op.clone()),
        ("result".into(), Value::Int(0)),
    ]);
    let ins = Value::Obj(vec![
        ("kind".into(), Value::Str("Effect".into())),
        ("args".into(), one),
    ]);
    let body = Value::Obj(vec![("instructions".into(), Value::Arr(vec![ins]))]);
    ability::body(Some(&body), Vec::new()).map(|b| b.effects)
}

/// Target 0 put onto the battlefield with the arrival states `states`.
fn put(states: &str) -> Value {
    let text = format!(
        r#"{{"kind":"Move","args":{{"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"slot":0,"index":0}}}}}},"destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[{states}],"tapped":false}},"controller":{{"Player":{{"kind":"AbilityController"}}}}}}}},"qualifiers":[]}}}}"#
    );
    parse(text.as_bytes()).expect("sample JSON parses")
}

/// "If it's a [type], it enters [so]."
fn when(card_type: &str, counters: &str, tapped: bool, states: &str) -> String {
    format!(
        r#"{{"When":{{"filter":{{"kind":"CardType","args":"{card_type}"}},"entry":{{"controller":null,"counters":[{counters}],"states":[{states}],"tapped":{tapped}}}}}}}"#
    )
}

const PLUS: &str = r#"[{"PowerToughness":[1,1]},{"kind":"Constant","args":2}]"#;

fn says(test: CardType, tapped: bool, counters: Vec<(Counter, Num)>) -> Effect {
    Effect::EntersWhen(Box::new(EntersWhen {
        test: Filter::Type(test),
        tapped,
        counters,
    }))
}

#[test]
fn each_state_is_one_effect_behind_the_plain_put() {
    let v = put(&format!("{},{}", when("Creature", PLUS, false, ""), when("Land", "", true, "")));
    let out = put_effects(&v).expect("the arrival lowers");
    let plain = put_effects(&put("")).expect("a plain put lowers");
    assert_eq!(out[..1], plain[..], "the put says nothing of the states");
    assert_eq!(
        out[1..],
        [
            says(CardType::Creature, false, vec![(Counter::PlusOne, Num::Fixed(2))]),
            says(CardType::Land, true, vec![]),
        ]
    );
    assert!(format!("{plain:?}").contains(&format!("{:?}", ObjRef::Target(0))));
}

/// What the effect cannot say refuses: nothing at all, another state, an attack.
#[test]
fn another_entry_refuses_by_its_shape() {
    for states in [
        when("Creature", "", false, ""),
        when("Creature", PLUS, false, r#""Transformed""#),
        when("Creature", "", true, r#"{"Attacking":{"player":null,"or_planeswalker":false}}"#),
    ] {
        let why = put_effects(&put(&states)).expect_err("it refuses");
        assert_eq!(why, "shape:arrival when", "{states}");
    }
    let both = format!("{},\"Transformed\"", when("Creature", PLUS, false, ""));
    put_effects(&put(&both)).expect_err("a state beside them refuses");
}
