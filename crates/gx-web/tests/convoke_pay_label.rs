//! #1461 item 47: a mana window's convoke/improvise options (CR 702.51a,
//! 702.126a) name the permanent they tap and the pip they pay. The wire sends
//! `"src"` and `"pip"` and no `"n"` for them (`gx-server::view::operand`), so
//! each option's label must read the pip, not an absent operand.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_front::json::{self, Value};
use gx_web::ask::{self, Cx};
use gx_web::board::{Def, Names};

/// The tapped permanent's slot and card.
const CARD: i64 = 142;
const NAME: &str = "Stub Convoke Bear";

/// A mana window's session decision with two convoke options for the same
/// permanent: `pip` 0 (`{W}`) and 7 (`{1}`), neither carrying `"n"`.
const DECISION: &str = r#"{
    "kind": "mana", "topic": "mana", "answerer": 0, "tag": 9, "pay": {},
    "options": [
        {"id": 1, "act": "choose", "own": 0, "pip": 0,
         "src": {"o": 37, "card": 142, "own": 0, "ctl": 0}},
        {"id": 2, "act": "choose", "own": 0, "pip": 7,
         "src": {"o": 37, "card": 142, "own": 0, "ctl": 0}}
    ]
}"#;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("{e:?}: {s}"))
}

fn label(v: &Value, index: usize) -> String {
    v.get("options")
        .and_then(Value::arr)
        .and_then(|o| o.get(index))
        .and_then(|o| o.get("label"))
        .and_then(Value::str)
        .unwrap_or_else(|| panic!("no label at option {index} of {v:?}"))
        .to_owned()
}

/// The two payments label differently and name their pip: `{W}` for the
/// white pip, `{1}` for a generic one. On main both render `Choose 0`.
#[test]
fn convoke_pay_options_label_the_pip_they_pay() {
    let mut defs = BTreeMap::new();
    defs.insert(
        u16::try_from(CARD).expect("a card id"),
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
    let white = label(&v, 0);
    let generic = label(&v, 1);
    assert!(
        white.contains(NAME),
        "the white option names the permanent it taps: {white:?}"
    );
    assert!(
        generic.contains(NAME),
        "the generic option names the permanent it taps: {generic:?}"
    );
    assert!(
        white.contains("{W}"),
        "the white option names its pip: {white:?}"
    );
    assert!(
        generic.contains("{1}"),
        "the generic option names its pip: {generic:?}"
    );
    assert_ne!(white, generic, "the two payments label the same");
}
