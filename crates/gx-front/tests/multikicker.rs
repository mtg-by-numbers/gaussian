//! Printed multikicker lowers to `Ability::Casting(Casting::Multikicker(Pips))`
//! when its cost is mana with fixed pips, and refuses otherwise as
//! `engine:mechanic Multikicker` (CR 702.33c).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::mech;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::effect::Mana;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn multikicker(cost: &str, amount: &str, filter: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Mechanic","args":{{"mechanic":"Multikicker","cost":{{"parts":[{{"Mana":[{cost}]}}]}},"amount":{amount},"filter":{filter}}}}}"#
    ))
}

/// CR 702.33c: "Multikicker {1}" is an optional additional cost paid any
/// number of times.
#[test]
fn a_generic_multikicker_lowers_to_a_casting_record() {
    assert!(mech::MECHANICS.contains(&"Multikicker"));
    let v = multikicker(r#"{"Generic":1}"#, "null", "null");
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Multikicker(vec![
            (None, 1)
        ])))))
    );
}

/// CR 702.33c: a coloured multikicker cost keeps its colour, generic last
/// (the kicker's pip order).
#[test]
fn a_coloured_multikicker_keeps_its_pips() {
    let v = multikicker(r#"{"Generic":1},{"Color":"Blue"}"#, "null", "null");
    assert_eq!(
        mech::ability(&v),
        Some(Ok(Ability::Casting(Box::new(Casting::Multikicker(vec![
            (Some(Mana::U), 1),
            (None, 1)
        ])))))
    );
}

/// An `{X}`, hybrid or Phyrexian multikicker cost, or one with an amount or a
/// filter, is a variant the engine does not run.
#[test]
fn a_multikicker_variant_refuses_by_name() {
    for v in [
        multikicker(r#""X""#, "null", "null"),
        multikicker(r#"{"Hybrid":["White","Blue"]}"#, "null", "null"),
        multikicker(
            r#"{"Generic":1}"#,
            r#"{"kind":"Constant","args":2}"#,
            "null",
        ),
        multikicker(
            r#"{"Generic":1}"#,
            "null",
            r#"{"kind":"CardType","args":"Creature"}"#,
        ),
    ] {
        assert_eq!(
            mech::ability(&v),
            Some(Err("engine:mechanic Multikicker".to_owned())),
            "sample should refuse: {v:?}"
        );
    }
}
