//! An ability about the creatures blocking an object that has always left the battlefield as the
//! ability asks (CR 506.4, 608.2h) refuses by name: nobody keeps who blocked it. The samples are
//! hand-written in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::lanes::blocking::refused;

const BLOCKING: &str = r#"{"kind":"BlockingObject","args":{"kind":"Source"}}"#;
const LEFT: &str = "shape:creatures blocking an object that left";

fn why(kind: &str, fields: &str) -> Option<String> {
    let text = format!(
        r#"{{"kind":"{kind}","args":{{"body":{{"kind":"Zone","args":{{"filter":{BLOCKING}}}}},{fields}}}}}"#
    );
    refused(&parse(text.as_bytes()).expect("sample JSON parses"))
}

/// The source dies, leaves, or is sacrificed as the cost: it is out of its pairs by then.
#[test]
fn an_ability_that_asks_after_its_attacker_left_refuses() {
    for event in [
        r#""event":{"ZoneChange":{"from":"Battlefield","to":"Graveyard"}}"#,
        r#""event":{"Object":{"event":"LeavesBattlefield"}}"#,
    ] {
        assert_eq!(why("Triggered", event).as_deref(), Some(LEFT), "{event}");
    }
    let cost = r#""cost":{"parts":[{"Sacrifice":{"objects":{"kind":"One","args":{"kind":"Source"}}}}]}"#;
    assert_eq!(why("Activated", cost).as_deref(), Some(LEFT));
}

/// An attacker that is still there, and a cost that gives up something else, are answered.
#[test]
fn an_ability_whose_attacker_is_there_is_not_refused() {
    let blocked = r#""event":{"Object":{"event":"BecomesBlocked"}}"#;
    assert_eq!(why("Triggered", blocked), None);
    let cost = r#""cost":{"parts":[{"Sacrifice":{"objects":{"kind":"Zone","args":{"kind":"Any"}}}}]}"#;
    assert_eq!(why("Activated", cost), None);
}
