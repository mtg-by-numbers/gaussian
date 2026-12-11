//! Lowering "activate only once" (`limits.once`, CR 602.5b) onto
//! `gx_ir::ability::Limits::once`, on both the shared path and the conditions
//! lane's, and the refusal of a `once` that is not a boolean. Hand-built JSON in
//! the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Limits};
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

/// One mana-cost activated ability whose limits carry `once` and `condition`.
fn lower(once: &str, condition: &str) -> Result<Limits, String> {
    let a = json(&format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}},
            "limits":{{"activators":null,"condition":{condition},"keyword":null,"modifiers":[],"once":{once},"once_each_turn":false,"sorcery":true}},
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

/// "Activate only once" sets the one bit and keeps the timing beside it.
#[test]
fn once_true_sets_the_bit() {
    let l = lower("true", "null").expect("lowers");
    assert!(l.once && l.sorcery && !l.once_each_turn);
}

/// A false `once` leaves the bit clear.
#[test]
fn once_false_leaves_it_clear() {
    assert!(!lower("false", "null").expect("lowers").once);
}

/// The bit rides beside a condition (the conditions lane's path).
#[test]
fn the_bit_rides_beside_a_condition() {
    let l = lower("true", COND).expect("lowers");
    assert!(l.once && l.cond.is_some());
}

/// A `once` that is neither true nor false refuses by name, on both paths.
#[test]
fn a_non_boolean_once_refuses() {
    for cond in ["null", COND] {
        for once in ["null", "1", r#""yes""#] {
            assert_eq!(
                lower(once, cond),
                Err("shape:activation limits".to_owned()),
                "{once} {cond}"
            );
        }
    }
}

/// CR 702.178a: an Exhaust activated ability carries `keyword: "Exhaust"` and
/// `once: true`, lowering to `Limits { once: true, .. }`; `once: false` refuses.
#[test]
fn exhaust_keyword_lowers_with_once_true_and_refuses_false() {
    let mk = |once: &str| {
        let a = json(&format!(
            r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
                "cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},
                "limits":{{"activators":null,"condition":null,"keyword":"Exhaust","modifiers":[],"once":{once},"once_each_turn":false,"sorcery":false}},
                "announcement":{{"modes":null,"targets":[]}},
                "body":{BODY}}}}}"#
        ));
        ability::ability(&a)
    };
    let Ok(Ability::Activated { limits, .. }) = mk("true") else {
        panic!("exhaust with once=true should lower");
    };
    assert!(limits.once && !limits.once_each_turn && !limits.sorcery);
    assert_eq!(mk("false"), Err("shape:activation limits".to_owned()));
}
