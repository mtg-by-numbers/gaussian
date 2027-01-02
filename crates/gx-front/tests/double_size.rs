//! "Double its power" and a pump by a multiple of the affected object's own size
//! lower as `Change::Times` (CR 613.4c, 701.10a): the effect
//! multiplies each affected object's size, so one value for the whole effect
//! (`PumpExpr`, CR 611.2d) cannot carry it. Every other use of
//! `ObjectRef::Affected` still refuses, and `filter::obj_ref` still refuses the
//! reference itself. Invented shapes only.

gx_alloc::install!();

use gx_front::ir::change::{Amount, Change};
use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::effects::effect;
use gx_front::lower::filter;

/// The creatures you control (CR 109.5, 115.1).
const YOUR_CREATURES: &str = r#"{"kind":"Zone","args":{"kind":"Permanent",
    "scope":{"Shared":"Battlefield"},
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}"#;

/// `{"ObjectProperty": the affected object's own <property>}.`
fn own(property: &str) -> String {
    format!(
        r#"{{"kind":"ObjectProperty","args":{{"object":{{"kind":"Affected"}},
        "property":"{property}","information":"CurrentOrLastKnown"}}}}"#
    )
}

/// A `Pump` of `power` and `toughness` over the creatures you control.
fn pump(power: &str, toughness: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":"EndOfTurn","evaluation":"Snapshot",
            "affected":{{"Objects":{YOUR_CREATURES}}},
            "changes":[{{"kind":"Pump","args":{{"power":{power},"toughness":{toughness}}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn changes(e: Result<Effect, String>) -> Result<Vec<Change>, String> {
    match e? {
        Effect::Continuous(c) => Ok(c.changes),
        other => Err(format!("not a continuous effect: {other:?}")),
    }
}

/// The effect that doubles `stats` `times` times over the creatures you control.
fn double(stats: &str, times: &str) -> Value {
    let change = format!(r#"[{{"kind":"DoubleStats","args":{{"stats":"{stats}","times":{times}}}}}]"#);
    let change = parse(change.as_bytes()).expect("sample JSON parses");
    let Value::Obj(mut e) = pump("0", "0") else {
        panic!("an effect is an object")
    };
    for (k, v) in &mut e {
        if k == "changes" {
            *v = change.clone();
        }
    }
    Value::Obj(e)
}

/// "Double its power", its toughness or both (CR 701.10a).
#[test]
fn a_size_doubles_on_the_sides_named() {
    for (stats, power, toughness) in [("Power", 2, 1), ("Toughness", 1, 2), ("PowerAndToughness", 2, 2)] {
        let e = effect(&double(stats, r#"{"kind":"Constant","args":1}"#));
        assert_eq!(changes(e), Ok(vec![Change::Times { power, toughness }]));
    }
}

/// "Triple its power and toughness" (CR 701.11a).
#[test]
fn twice_the_size_more_triples() {
    let twice = |p: &str| {
        let two = r#"{"kind":"Constant","args":2}"#;
        format!(r#"{{"kind":"Multiply","args":[{two},{}]}}"#, own(p))
    };
    let v = pump(&twice("Power"), &twice("Toughness"));
    let want = Change::Times { power: 3, toughness: 3 };
    assert_eq!(changes(effect(&v)), Ok(vec![want]));
}

/// "Gets +X/+0, where X is its power" is not a doubling: X is 0 below zero (CR 107.1b).
#[test]
fn a_pump_by_the_size_itself_is_no_doubling() {
    let v = pump(&own("Power"), r#"{"kind":"Constant","args":0}"#);
    assert_eq!(effect(&v), Err("shape:pump of the affected object".to_string()));
}

/// A side that adds another number is not a doubling, and its reference has no other home.
#[test]
fn one_side_of_the_pairing_refuses() {
    let want = "shape:pump of the affected object".to_string();
    let v = pump(&own("Power"), r#"{"kind":"Constant","args":1}"#);
    assert_eq!(effect(&v), Err(want.clone()));
    let v = pump(r#"{"kind":"Constant","args":1}"#, &own("Toughness"));
    assert_eq!(effect(&v), Err(want));
}

/// Another property or another information of the affected object refuses.
#[test]
fn another_property_or_information_refuses() {
    let want = "shape:pump of the affected object".to_string();
    let v = pump(&own("Power"), &own("Power"));
    assert_eq!(effect(&v), Err(want.clone()));
    let mana_value = r#"{"kind":"ObjectProperty","args":{"object":{"kind":"Affected"},
        "property":"ManaValue","information":"CurrentOrLastKnown"}}"#;
    let v = pump(mana_value, &own("Toughness"));
    assert_eq!(effect(&v), Err(want));
}

/// A constant pump is still a fixed pump, not a doubling.
#[test]
fn a_constant_pump_is_fixed() {
    let v = pump(
        r#"{"kind":"Constant","args":2}"#,
        r#"{"kind":"Constant","args":2}"#,
    );
    let want = Change::Pump {
        power: Amount::Fixed(2),
        toughness: Amount::Fixed(2),
    };
    assert_eq!(changes(effect(&v)), Ok(vec![want]));
}

/// `ObjectRef::Affected` itself still refuses: only the pump pairing reads it.
#[test]
fn the_reference_itself_still_refuses() {
    let reference = parse(br#"{"kind":"Affected"}"#).expect("sample JSON parses");
    assert_eq!(
        filter::obj_ref(&reference),
        Err("ObjectRef::Affected".into())
    );
}

/// "Double its power X times" is no one factor: it refuses by name.
#[test]
fn a_size_doubled_a_number_of_times_refuses() {
    let refused = Err("shape:a size doubled a number of times".to_owned());
    assert_eq!(effect(&double("Power", r#"{"kind":"AnnouncedX"}"#)), refused);
}
