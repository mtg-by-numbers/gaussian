//! The anyof family's stub (`gx_front::lower::anyof`): its hook returns `None`, so a
//! trigger on any of several events (CR 603.2) refuses by its event kind as before.
//! The anyof family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, anyof};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn anyof_registers_no_kinds_yet() {
    assert!(anyof::KINDS.is_empty());
    assert_eq!(anyof::VERSION, "anyof/0");
}

#[test]
fn anyof_hook_is_a_stub() {
    let a = json(r#"{"kind":"Triggered","args":{"event":{"AnyOf":[]}}}"#);
    assert!(anyof::abilities(&a).is_none());
}

#[test]
fn anyof_site_keeps_todays_refusal() {
    let a = json(
        r#"{"kind":"Triggered","args":{"intervening_if":null,"limits":{},
            "event":{"AnyOf":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "EventSpec::AnyOf");
}
