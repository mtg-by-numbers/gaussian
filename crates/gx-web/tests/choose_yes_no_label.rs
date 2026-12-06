//! A yes-or-no decision (a "you may" or whether to pay, CR 608.2d, 118.12;
//! the session's `yes_no` topic) lists `CHOOSE | 0` (no) and `CHOOSE | 1`
//! (yes) with no object. The browser must read Yes and No, never the
//! operand: on main both options rendered `Choose 0` and `Choose 1`.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::ask::{self, Cx};
use gx_web::board::Names;

/// The session's decision line for a "you may" asked of seat 0, as
/// `gx-server::view` writes it (ids are the engine's action codes).
const DECISION: &str = r#"{
    "kind": "choose", "topic": "yes_no", "answerer": 0, "tag": 9,
    "options": [
        {"id": 1879048192, "act": "choose", "n": 0},
        {"id": 1879048193, "act": "choose", "n": 1}
    ]
}"#;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn opt(v: &Value, i: usize) -> &Value {
    v.get("options")
        .and_then(Value::arr)
        .and_then(|o| o.get(i))
        .unwrap_or_else(|| panic!("no option {i} in {v:?}"))
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::str).unwrap_or("")
}

#[test]
fn a_yes_no_choice_reads_yes_and_no() {
    let defs = BTreeMap::new();
    let seats = vec!["You".to_owned(), "Seat 1".to_owned()];
    let cx = Cx {
        names: Names {
            defs: &defs,
            moves: &[],
        },
        seats: &seats,
        attackers: &[],
        pool: &[],
    };
    let p = ask::pending(&parse(DECISION), &cx, 1, 3);
    let v = parse(&p.json);
    assert_eq!(text(&v, "kind"), "choose");
    let prompt = text(&v, "prompt");
    assert!(
        prompt.contains("yes or no"),
        "the prompt asks it: {prompt:?}"
    );
    let (no, yes) = (opt(&v, 0), opt(&v, 1));
    assert_eq!((text(no, "kind"), text(no, "label")), ("no", "No"));
    assert_eq!((text(yes, "kind"), text(yes, "label")), ("yes", "Yes"));
    // Each index still answers the session id it was listed with.
    assert_eq!(p.answer(1, &[1]), Ok((vec![1_879_048_193], None)));
    assert_eq!(p.answer(1, &[0]), Ok((vec![1_879_048_192], None)));
}
