//! A pump whose two amounts are the affected object's own current power and
//! toughness lowers as `Change::Double` (CR 613.4c, 701.10a): the effect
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
    assert_eq!(changes(effect(&v)), Ok(vec![Change::Double]));
}

/// One side alone is not a doubling, and its reference has no other home.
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

/// The census's kind gate acknowledges the reference, so a card that uses it
/// reaches the lowering that reads it in the pump pairing.
#[test]
fn the_kind_gate_acknowledges_the_reference() {
    assert!(gx_front::lower::LOWERED.contains(&"ObjectRef::Affected"));
}
