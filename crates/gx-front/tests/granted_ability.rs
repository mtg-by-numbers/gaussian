//! `Change::GrantAbility` (CR 613.1f, 113.10): a plain static that gives its
//! objects an activated or a triggered ability lowers to the granted ability;
//! every other payload keeps its refusal by the change's name.
//! Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::change::Change;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// "Gain 1 life": the smallest body an ability can carry.
const BODY: &str = r#"{"instructions":[{"args":{"operation":{"args":{
    "amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},
    "kind":"GainLife"},"result":4294967295},"kind":"Effect"}]}"#;

/// A "{T}: gain 1 life" activated ability.
fn activated() -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{BODY},
        "cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,
        "modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}}}}"#
    )
}

/// A "whenever this creature attacks, gain 1 life" triggered ability.
fn triggered() -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[]}},"body":{BODY},
        "event":{{"Object":{{"event":"Attacks","objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}}}}}"#
    )
}

/// One plain static over the card's own source whose one change grants `payload`.
fn grant(payload: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary",
        "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
        "changes":[{{"kind":"GrantAbility","args":{payload}}}]}}}}"#
    ))
}

fn granted(v: &Value) -> Result<Ability, String> {
    match ability::ability(v)? {
        Ability::Static(s) => match s.changes.as_slice() {
            [Change::GrantAbility(a)] => Ok((**a).clone()),
            other => panic!("expected one grant, got {other:?}"),
        },
        other => panic!("expected a static, got {other:?}"),
    }
}

/// CR 613.1f, 113.10: a granted activated ability is the lowered ability.
#[test]
fn a_granted_activated_ability_lowers() {
    let got = granted(&grant(&activated())).expect("the grant lowers");
    assert!(matches!(got, Ability::Activated { .. }), "{got:?}");
}

/// CR 613.1f, 113.10, 603.1: a granted triggered ability is the lowered ability.
#[test]
fn a_granted_triggered_ability_lowers() {
    let got = granted(&grant(&triggered())).expect("the grant lowers");
    assert!(matches!(got, Ability::Triggered { .. }), "{got:?}");
}

/// Any other payload (a mechanic here) refuses by the change's name.
#[test]
fn another_payload_keeps_the_refusal() {
    let mech = r#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"Convoke"}}"#;
    assert_eq!(
        granted(&grant(mech)).expect_err("refused"),
        "Change::GrantAbility"
    );
}

/// A granted ability whose own body does not lower refuses with its own reason.
#[test]
fn an_unlowerable_body_refuses_with_its_own_reason() {
    let bad = activated().replace("GainLife", "NoSuchOperation");
    let e = granted(&grant(&bad)).expect_err("refused");
    assert_ne!(e, "Change::GrantAbility", "{e}");
}
