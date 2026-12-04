//! CR 701.19c: "destroy ... It can't be regenerated" is written by the
//! release as `Destroy { objects, regeneration: false }`. The IR's
//! `Effect::Destroy` has no field for the clause and the engine has no
//! flag that skips a regeneration shield, so the lowering refuses it by name
//! (`engine:destroy without regeneration`) rather than compiling a plain
//! destroy that a shield would replace (#2146). `regeneration: true` (the
//! ordinary destroy) still lowers.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

/// The release's `Destroy` of the first target, with `regeneration`.
fn destroy(regeneration: bool) -> Value {
    let s = format!(
        r#"{{"kind":"Destroy","args":{{
            "objects":{{"args":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},"kind":"One"}},
            "regeneration":{regeneration}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn cant_be_regenerated_refuses_by_name() {
    let got = ability::effect(&destroy(false))
        .map(|_| ())
        .map_err(|e| e.to_string());
    assert_eq!(got, Err("engine:destroy without regeneration".to_owned()));
}

#[test]
fn an_ordinary_destroy_still_lowers() {
    let got = ability::effect(&destroy(true)).expect("lowers");
    assert!(matches!(got, Effect::Destroy(_)), "{got:?}");
}

/// The union path (`ObjectSet::Union`, CR 608.2f) refuses the clause too.
#[test]
fn a_union_destroy_that_cant_be_regenerated_refuses() {
    let one = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let s = format!(
        r#"{{"kind":"Destroy","args":{{
            "objects":{{"kind":"Union","args":[{one},{one}]}},
            "regeneration":false}}}}"#
    );
    let op = parse(s.as_bytes()).expect("sample JSON parses");
    let got = ability::effects(&op).map(|_| ()).map_err(|e| e.to_string());
    assert_eq!(got, Err("engine:destroy without regeneration".to_owned()));
}
