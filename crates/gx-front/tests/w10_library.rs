//! The library family's stub (`gx_front::lower::library`): its hook returns `None`, so a
//! search, shuffle, scry or surveil, and a move onto the battlefield or of selected
//! objects, refuse as before (CR 701.23, 701.22). The library family edits this file
//! alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, library};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn library_registers_no_kinds_yet() {
    assert!(library::KINDS.is_empty());
    assert_eq!(library::VERSION, "library/0");
}

#[test]
fn library_hook_is_a_stub() {
    let a = json("{}");
    for k in ["Search", "Shuffle", "Scry", "Surveil", "Move"] {
        assert!(library::effect(k, &a).is_none(), "{k}");
    }
}

#[test]
fn library_sites_keep_todays_refusals() {
    for k in ["Search", "Shuffle", "Scry", "Surveil"] {
        let e = json(&format!(r#"{{"kind":"{k}","args":{{}}}}"#));
        assert_eq!(refusal(ability::effect(&e)), format!("Operation::{k}"));
    }
    // A move of selected objects onto the battlefield falls through to
    // today's `Move` arm and its refusal.
    let e = json(
        r#"{"kind":"Move","args":{"objects":{"kind":"Selected","args":0},
            "destination":{"Battlefield":{"arrival":{}}},"qualifiers":[]}}"#,
    );
    assert_eq!(refusal(ability::effect(&e)), "ObjectSet::Selected");
}
