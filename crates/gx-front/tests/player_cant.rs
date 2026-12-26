//! "Players can't gain life" and "players can't draw cards" (CR 101.2, 119.7, 121.3): the two
//! actions are lowered in a static that prohibits them bare, and nowhere else. The samples are
//! hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::lanes::exempt;

fn ability(kind: &str, changes: &str) -> gx_front::json::Value {
    let text = format!(
        r#"{{"kind":"{kind}","args":{{"kind":"Ordinary","changes":[{changes}]}}}}"#
    );
    parse(text.as_bytes()).expect("sample JSON parses")
}

fn cant(action: &str) -> String {
    format!(r#"{{"kind":"PlayerRule","args":{{"Prohibit":{action}}}}}"#)
}

const GAIN: &str = "PlayerAction::GainLife";
const DRAW: &str = "PlayerAction::Draw";

/// CR 101.2: each action of a static that prohibits it, alone or beside the other.
#[test]
fn a_static_that_prohibits_the_bare_action_lowers_it() {
    let both = ability("Static", &[cant(r#""Draw""#), cant(r#""GainLife""#)].join(","));
    assert!(exempt(&both, GAIN) && exempt(&both, DRAW));
    let one = ability("Static", &cant(r#""GainLife""#));
    assert!(exempt(&one, GAIN) && !exempt(&one, DRAW));
}

/// A limit beside the action, another change beside it, and any other ability keep the refusal.
#[test]
fn any_other_shape_keeps_its_refusal() {
    let limited = ability("Static", &cant(r#"{"Draw":{"over":1}}"#));
    assert!(!exempt(&limited, DRAW));
    let beside = ability(
        "Static",
        &[cant(r#""Draw""#), r#"{"kind":"SetController"}"#.to_owned()].join(","),
    );
    assert!(!exempt(&beside, DRAW));
    assert!(!exempt(&ability("Triggered", &cant(r#""Draw""#)), DRAW));
}
