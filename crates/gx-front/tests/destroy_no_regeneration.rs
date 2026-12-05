//! CR 701.19c: "destroy ... It can't be regenerated" is written by the
//! release as `Destroy { objects, regeneration: false }`. It lowers to
//! `Effect::DestroyNoRegen`, on the plain path and the union path, so the
//! clause is carried and no regeneration shield applies (#2146);
//! `regeneration: true` (the ordinary destroy) lowers to `Effect::Destroy`.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

const ONE: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;

/// The release's `Destroy` of `objects`, with `regeneration`.
fn destroy(objects: &str, regeneration: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Destroy","args":{{"objects":{objects},"regeneration":{regeneration}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn cant_be_regenerated_lowers_to_destroy_no_regen() {
    let got = ability::effect(&destroy(ONE, "false")).expect("lowers");
    assert_eq!(got, Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(0))));
}

#[test]
fn an_ordinary_destroy_still_lowers_to_destroy() {
    let got = ability::effect(&destroy(ONE, "true")).expect("lowers");
    assert_eq!(got, Effect::Destroy(ObjSet::One(ObjRef::Target(0))));
}

/// A `regeneration` that is not a boolean refuses by name, never a guess.
#[test]
fn a_malformed_regeneration_refuses() {
    let got = ability::effect(&destroy(ONE, "3")).map_err(|e| e.to_string());
    assert_eq!(got, Err("shape:destroy regeneration".to_owned()));
}

/// The union path (`ObjectSet::Union`, CR 608.2f) carries the clause on
/// every arm.
#[test]
fn a_union_destroy_that_cant_be_regenerated_carries_it() {
    let union = format!(r#"{{"kind":"Union","args":[{ONE},{ONE}]}}"#);
    let got = ability::effects(&destroy(&union, "false")).expect("lowers");
    let mut arms = 0;
    let mut walk = |e: &Effect| match e {
        Effect::DestroyNoRegen(_) => arms += 1,
        Effect::Destroy(_) => panic!("a union arm dropped the clause: {got:?}"),
        _ => {}
    };
    for e in &got {
        match e {
            Effect::If { then, .. } => then.iter().for_each(&mut walk),
            e => walk(e),
        }
    }
    assert_eq!(arms, 2, "one can't-be-regenerated arm per member: {got:?}");
}
