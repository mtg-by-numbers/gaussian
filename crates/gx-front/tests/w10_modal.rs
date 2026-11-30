//! The modal family's stub (`gx_front::lower::modal`): its hook returns `None`, so a
//! spell with modes (CR 700.2a) refuses as `ModeSelection` and a spell without them
//! takes today's path. The modal family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, modal};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn modal_registers_no_kinds_yet() {
    assert!(modal::KINDS.is_empty());
    assert_eq!(modal::VERSION, "modal/0");
}

#[test]
fn modal_hook_is_a_stub() {
    assert!(modal::spell(&json(r#"{"announcement":{"modes":{}}}"#)).is_none());
}

#[test]
fn modal_site_keeps_todays_refusals() {
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":{"count":1},"targets":[]},
            "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "ModeSelection");
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:empty body");
}
