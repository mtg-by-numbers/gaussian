//! The costred family's stub (`gx_front::lower::costred`): its hook runs first on every
//! `Static` and returns `None`, so every static ability lowers or refuses through the
//! static lowering as before (CR 601.2f, 604.1). The costred family edits this file
//! alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, costred, statics};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn costred_registers_no_kinds_yet() {
    assert!(costred::KINDS.is_empty());
    assert_eq!(costred::VERSION, "costred/0");
}

#[test]
fn costred_hook_is_a_stub() {
    assert!(costred::ability(&json(r#"{"changes":[]}"#)).is_none());
}

#[test]
fn costred_site_keeps_the_static_path() {
    let x = r#"{"changes":[{"PlayerRule":{"SpellCost":{}}}]}"#;
    let a = json(&format!(r#"{{"kind":"Static","args":{x}}}"#));
    assert_eq!(
        refusal(ability::ability(&a)),
        refusal(statics::ability(&json(x)))
    );
}
