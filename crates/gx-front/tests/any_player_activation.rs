//! Lowering "any player may activate this ability" (`limits.activators`
//! `{"kind":"All"}`, CR 602.2) onto `gx_ir::ability::Limits::any_player`, and
//! the refusal of every other activators node. Hand-built JSON in the
//! parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Limits};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// One mana-cost activated ability whose limits carry `activators` and `condition`.
fn lower(activators: &str, condition: &str) -> Result<Limits, String> {
    let a = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}},
            "limits":{{"activators":{activators},"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{BODY}}}}}"#
    ));
    match ability::ability(&a) {
        Ok(Ability::Activated { limits, .. }) => Ok(limits),
        Ok(other) => panic!("expected an activated ability, got {other:?}"),
        Err(e) => Err(e.to_string()),
    }
}

const COND: &str = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;

/// "Any player may activate this ability" sets the one bit.
#[test]
fn the_all_activators_node_sets_any_player() {
    let l = lower(r#"{"kind":"All"}"#, "null").expect("lowers");
    assert!(l.any_player);
    assert_eq!(
        l,
        Limits {
            any_player: true,
            ..Limits::default()
        }
    );
}

/// A null node leaves the bit clear.
#[test]
fn a_null_activators_node_leaves_it_clear() {
    assert!(!lower("null", "null").expect("lowers").any_player);
}

/// The bit rides beside a condition (the conditions lane's path).
#[test]
fn the_bit_rides_beside_a_condition() {
    let l = lower(r#"{"kind":"All"}"#, COND).expect("lowers");
    assert!(l.any_player && l.cond.is_some());
}

/// Any other activators node still refuses by name, on both paths.
#[test]
fn another_activators_node_refuses() {
    for cond in ["null", COND] {
        for a in [
            r#"{"kind":"Opponents"}"#,
            r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
            r#"{"kind":"All","args":1}"#,
        ] {
            assert_eq!(
                lower(a, cond),
                Err("shape:activation limits".to_owned()),
                "{a} {cond}"
            );
        }
    }
}
