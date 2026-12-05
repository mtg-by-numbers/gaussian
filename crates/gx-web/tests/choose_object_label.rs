//! #2424: a decision that asks the seat to choose among objects (a discard, a
//! sacrifice, a search's finds; CR 701.9, 701.21, 701.23a) lists each option
//! with the object it names (`"src"`, `gx-server::view::operand`). Each option
//! must label the card, never the operand number; an object the seat may not
//! know (no `"card"`, CR 101.4a) reads as a hidden card.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::ask::{self, Cx};
use gx_web::board::{Def, Names};

const NAME: &str = "Stub Discard Bear";

/// A hand choice (own card, known) and a library choice (card unknown).
const DECISION: &str = r#"{
    "kind": "choose", "topic": "hand", "answerer": 0, "tag": 4,
    "options": [
        {"id": 1, "act": "choose", "n": 53, "own": 0,
         "src": {"o": 37, "card": 142, "own": 0, "ctl": 0}},
        {"id": 2, "act": "choose", "n": 54, "own": 0,
         "src": {"o": 38, "own": 1, "ctl": 1}}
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

/// On main both options render `Choose 53` and `Choose 54`.
#[test]
fn a_choose_object_option_labels_its_card() {
    let mut defs = BTreeMap::new();
    defs.insert(
        142,
        Def {
            name: NAME.to_owned(),
            ..Def::default()
        },
    );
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
    let p = ask::pending(&parse(DECISION), &cx, 1, 1);
    let v = parse(&p.json);
    let known = opt(&v, 0);
    let label = known.get("label").and_then(Value::str).unwrap_or("");
    assert!(label.contains(NAME), "the known card is named: {label:?}");
    assert!(
        known.get("obj").is_some(),
        "the option carries its object id"
    );
    let hidden = opt(&v, 1);
    let label = hidden.get("label").and_then(Value::str).unwrap_or("");
    assert!(
        !label.chars().any(|c| c.is_ascii_digit()),
        "a hidden card shows no number: {label:?}"
    );
    assert!(
        label.contains("card"),
        "a hidden card placeholder: {label:?}"
    );
}
