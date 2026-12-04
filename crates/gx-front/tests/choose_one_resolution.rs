//! "Choose one: A or B" inside a resolving ability (CR 608.2d, 700.2): an
//! `Instruction::ChooseOne` lowers to `Effect::ChooseOne`, and an `Optional`
//! around it to `May([ChooseOne])`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::flow;
use gx_ir::effect::Effect;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{
    "amount":{"kind":"Constant","args":1},
    "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":0}}"#;

fn choose_one(decider: &str, offered: &str, options: &str) -> Value {
    json(&format!(
        r#"{{"kind":"ChooseOne","args":{{"decider":{{"kind":"{decider}"}},
            "offered":{offered},"options":[{options}]}}}}"#
    ))
}

fn option(body: &str) -> String {
    format!(r#"{{"instructions":[{body}]}}"#)
}

#[test]
fn choose_one_registers_its_kind() {
    assert!(flow::KINDS.contains(&"Instruction::ChooseOne"));
}

/// CR 608.2d: the controller's choice between two lists lowers to one effect.
#[test]
fn a_two_option_choice_by_the_controller_lowers() {
    let opts = format!("{},{}", option(DRAW), option(""));
    let i = choose_one("AbilityController", "null", &opts);
    let Some(Ok(Effect::ChooseOne(arms))) = flow::instruction(&i) else {
        panic!("a ChooseOne lowers: {:?}", flow::instruction(&i));
    };
    assert!(matches!(arms[0].as_slice(), [Effect::Draw(..)]));
    assert!(arms[1].is_empty());
}

/// The landfall shape: an `Optional` around a `ChooseOne`.
#[test]
fn an_optional_choice_lowers_to_a_may_of_the_choice() {
    let opts = format!("{},{}", option(DRAW), option(DRAW));
    let c = format!(
        r#"{{"kind":"ChooseOne","args":{{"decider":{{"kind":"AbilityController"}},
            "offered":null,"options":[{opts}]}}}}"#
    );
    let i = json(&format!(
        r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},
            "body":{{"instructions":[{c}]}}}}}}"#
    ));
    // The nested instruction is a non-`Effect` instruction: it goes through
    // `ability::instructions`, which reaches `flow::instruction`.
    let Some(Ok(Effect::May(steps))) = flow::instruction(&i) else {
        panic!("an Optional lowers: {:?}", flow::instruction(&i));
    };
    assert!(matches!(steps.as_slice(), [Effect::ChooseOne(_)]));
}

/// Another decider is not built.
#[test]
fn another_decider_refuses() {
    let opts = format!("{},{}", option(DRAW), option(DRAW));
    let i = choose_one("EachOpponent", "null", &opts);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one decider"));
}

/// An offered list, or other than two options, is not built.
#[test]
fn another_shape_refuses() {
    let two = format!("{},{}", option(DRAW), option(DRAW));
    let i = choose_one("AbilityController", "[]", &two);
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one options"));
    let i = choose_one("AbilityController", "null", &option(DRAW));
    let r = flow::instruction(&i).expect("the family answers");
    assert_eq!(r.err().as_deref(), Some("shape:choose one options"));
}
