//! "[Another player] may ..." (CR 608.2d): an `Optional` whose decider is not
//! the controller lowers to `Effect::MayBy` with that player; the controller's
//! own stays `Effect::May`. A search by that player is of their own library.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::flow;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{
    "amount":{"kind":"Constant","args":1},
    "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":0}}"#;

fn optional(decider: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Optional","args":{{"decider":{decider},
            "body":{{"instructions":[{DRAW}]}}}}}}"#
    ))
}

/// A target player decides.
#[test]
fn a_target_decides() {
    let i = optional(r#"{"kind":"Target","args":{"slot":0,"index":0}}"#);
    let Some(Ok(Effect::MayBy(who, steps))) = flow::instruction(&i) else {
        panic!("lowers: {:?}", flow::instruction(&i));
    };
    assert_eq!(who, PlayerRef::Target(0));
    assert!(matches!(steps.as_slice(), [Effect::Draw(..)]));
}

/// The controller of a target decides.
#[test]
fn a_targets_controller_decides() {
    let d = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
    let Some(Ok(Effect::MayBy(who, _))) = flow::instruction(&optional(d)) else {
        panic!("lowers");
    };
    assert!(matches!(who, PlayerRef::ControllerOf(_)));
}

/// The ability's controller keeps `May`.
#[test]
fn the_controller_keeps_may() {
    let i = optional(r#"{"kind":"AbilityController"}"#);
    assert!(matches!(flow::instruction(&i), Some(Ok(Effect::May(_)))));
}

/// A decider no player reference names refuses by name.
#[test]
fn an_unknown_decider_refuses() {
    let i = optional(r#"{"kind":"NoSuchPlayer"}"#);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:optional decider"));
}
