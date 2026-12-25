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

/// The attacker can be removed while the ability waits: a target or a set of its blockers is
/// refused, a bonus for the attacker itself is not (CR 608.2b, 608.2h).
#[test]
fn an_ability_that_waits_for_its_attackers_blockers_refuses() {
    let on = |body: &str| {
        let text = format!(
            r#"{{"kind":"Triggered","args":{{"event":{{"Object":{{"event":"BecomesBlocked"}}}},"body":{body}}}}}"#
        );
        refused(&parse(text.as_bytes()).expect("sample JSON parses"))
    };
    let count = format!(r#"{{"kind":"CountObjects","args":{{"filter":{BLOCKING}}}}}"#);
    let set = format!(r#"{{"kind":"Zone","args":{{"filter":{BLOCKING}}}}}"#);
    let pump = format!(r#"{{"kind":"Pump","args":{{"power":{count}}}}}"#);
    assert_eq!(on(&pump), None);
    assert_eq!(on(&set).as_deref(), Some(LEFT));
    assert_eq!(on(&count).as_deref(), Some(LEFT));
    let held = |of: &str| {
        format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"duration":{{"WhileControlled":{{"object":{{"kind":"{of}"}}}}}},"affected":{set}}}}}"#
        )
    };
    assert_eq!(on(&held("Source")), None);
    assert_eq!(on(&held("AbilityController")).as_deref(), Some(LEFT));
}
