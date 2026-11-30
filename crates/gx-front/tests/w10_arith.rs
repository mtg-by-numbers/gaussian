//! The arith family's stub (`gx_front::lower::arith`): its hook returns `None`, so a
//! computed number (CR 107.1) refuses by its `Expr::` kind as before. The arith family
//! edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{arith, filter};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn arith_registers_no_kinds_yet() {
    assert!(arith::KINDS.is_empty());
    assert_eq!(arith::VERSION, "arith/0");
}

#[test]
fn arith_hook_is_a_stub() {
    assert!(arith::number(&json(r#"{"kind":"Sum","args":[]}"#)).is_none());
}

#[test]
fn arith_site_keeps_todays_refusal() {
    let n = json(r#"{"kind":"Sum","args":[]}"#);
    assert_eq!(refusal(filter::number(&n)), "Expr::Sum");
}
