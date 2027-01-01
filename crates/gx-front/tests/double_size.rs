//! A pump whose two amounts are the affected object's own current power and
//! toughness lowers as `Change::Times` (CR 613.4c, 701.10a): the effect
//! doubles each affected object's size, so one value for the whole effect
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

/// Both amounts read the affected object's own size: one doubling.
#[test]
fn both_sides_read_the_affected_object_and_double() {
    let v = pump(&own("Power"), &own("Toughness"));
    assert_eq!(changes(effect(&v)), Ok(vec![Change::Times { power: 2, toughness: 2 }]));
}

/// "Double its power" (CR 701.10a) and "triple its power and toughness" (CR 701.11a).
#[test]
fn one_side_doubles_and_twice_the_size_triples() {
    let zero = r#"{"kind":"Constant","args":0}"#;
    let twice = |p: &str| {
        let two = r#"{"kind":"Constant","args":2}"#;
        format!(r#"{{"kind":"Multiply","args":[{two},{}]}}"#, own(p))
    };
    for (v, power, toughness) in [
        (pump(&own("Power"), zero), 2, 1),
        (pump(zero, &own("Toughness")), 1, 2),
        (pump(&twice("Power"), &twice("Toughness")), 3, 3),
    ] {
        let want = Change::Times { power, toughness };
        assert_eq!(changes(effect(&v)), Ok(vec![want]));
    }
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

/// "Double its power X times" is written as the size times `2^X - 1`: a size below zero goes down (CR
/// 701.10c) where a number that is worked out is 0 (CR 107.1b), so it refuses by name.
#[test]
fn a_size_doubled_a_number_of_times_refuses() {
    let num = |k: &str, a: &str| format!(r#"{{"kind":"{k}","args":{a}}}"#);
    let (one, two) = (num("Constant", "1"), num("Constant", "2"));
    let to_the_x = num("Exponentiate", &format!(r#"[{two},{{"kind":"AnnouncedX"}}]"#));
    let doublings = num("Subtract", &format!("[{to_the_x},{one}]"));
    let mul = |by: &str| num("Multiply", &format!("[{one},{by}]"));
    let read = |v: &str| filter::number(&parse(v.as_bytes()).expect("sample JSON parses"));
    let refused = Err("shape:a size doubled a number of times".to_owned());
    assert_eq!(read(&mul(&doublings)), refused);
    assert!(read(&mul(&to_the_x)).is_ok());
}
