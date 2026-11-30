//! The flow family's stubs (`gx_front::lower::flow`): its hooks return `None`, so a
//! body instruction that is not an effect and a trigger's intervening "if" refuse as
//! before (CR 608.2c, 603.4). The flow family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, flow};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn flow_registers_no_kinds_yet() {
    assert!(flow::KINDS.is_empty());
    assert_eq!(flow::VERSION, "flow/0");
}

#[test]
fn flow_hooks_are_stubs() {
    let i = json(r#"{"kind":"If","args":{}}"#);
    assert!(flow::instruction(&i).is_none());
    assert!(flow::intervening(&i).is_none());
}

#[test]
fn flow_sites_keep_todays_refusals() {
    // An `If` instruction (CR 608.2c): `Instruction::If`.
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"If","args":{}}]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "Instruction::If");
    // An intervening "if" (CR 603.4): `shape:intervening if`.
    let a = json(
        r#"{"kind":"Triggered","args":{"intervening_if":{"kind":"Compare","args":{}},
            "limits":{},"event":{"Turn":{}}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:intervening if");
}
