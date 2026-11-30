//! The enter family's stub (`gx_front::lower::enter`): its hook returns `None`, so a
//! replacement ability (CR 614.1c) refuses as `Ability::Replacement`, as before. The
//! enter family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, enter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn enter_registers_no_kinds_yet() {
    assert!(enter::KINDS.is_empty());
    assert_eq!(enter::VERSION, "enter/0");
}

#[test]
fn enter_hook_is_a_stub() {
    assert!(enter::ability(&json(r#"{"active":"SourceEntering"}"#)).is_none());
}

#[test]
fn enter_site_keeps_todays_refusal() {
    let a = json(r#"{"kind":"Replacement","args":{}}"#);
    assert_eq!(refusal(ability::ability(&a)), "Ability::Replacement");
}
