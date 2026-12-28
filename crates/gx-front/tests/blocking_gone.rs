//! An ability about the creatures blocking an object that has left the battlefield as the ability asks
//! (CR 506.4, 608.2h): of its source they are known as it left, so it lowers; of the event's object
//! nobody keeps them, so it refuses by name. The samples are hand-written in the parser's shape: no
//! card text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::lanes::blocking::refused;

const LEFT: &str = "shape:creatures blocking an object that left";

/// The filter of what blocks `of`.
fn blocking(of: &str) -> String {
    format!(r#"{{"kind":"BlockingObject","args":{{"kind":"{of}"}}}}"#)
}

fn why(kind: &str, of: &str, fields: &str) -> Option<String> {
    let filter = blocking(of);
    let text = format!(
        r#"{{"kind":"{kind}","args":{{"body":{{"kind":"Zone","args":{{"filter":{filter}}}}},{fields}}}}}"#
    );
    refused(&parse(text.as_bytes()).expect("sample JSON parses"))
}

/// The object dies, leaves, or is sacrificed as the cost: it is out of its pairs by then, and only
/// the source's last known information holds what blocked it (CR 113.7a).
#[test]
fn an_ability_that_asks_after_its_attacker_left_lowers_for_the_source_alone() {
    let sacrifice = |of: &str| {
        format!(
            r#""cost":{{"parts":[{{"Sacrifice":{{"objects":{{"kind":"One","args":{{"kind":"{of}"}}}}}}}}]}}"#
        )
    };
    for (kind, fields) in [
        (
            "Triggered",
            r#""event":{"ZoneChange":{"from":"Battlefield","to":"Graveyard"}}"#.to_string(),
        ),
        (
            "Triggered",
            r#""event":{"Object":{"event":"LeavesBattlefield"}}"#.to_string(),
        ),
        ("Activated", sacrifice("EventSubject")),
    ] {
        assert_eq!(why(kind, "EventSubject", &fields).as_deref(), Some(LEFT), "{fields}");
        assert_eq!(why(kind, "Source", &fields), None, "{fields}");
    }
    assert_eq!(why("Activated", "Source", &sacrifice("Source")), None);
}

/// The attacker can be removed while the ability waits (CR 608.2b, 608.2h): a target or a set of the
/// blockers of the event's object is refused, a bonus for that object itself is not, and all of them
/// lower for the source.
#[test]
fn an_ability_that_waits_for_its_attackers_blockers_lowers_for_the_source_alone() {
    let on = |body: &str| {
        let text = format!(
            r#"{{"kind":"Triggered","args":{{"event":{{"Object":{{"event":"BecomesBlocked"}}}},"body":{body}}}}}"#
        );
        refused(&parse(text.as_bytes()).expect("sample JSON parses"))
    };
    for (of, late) in [("Source", None), ("EventSubject", Some(LEFT))] {
        let of = blocking(of);
        let count = format!(r#"{{"kind":"CountObjects","args":{{"filter":{of}}}}}"#);
        let set = format!(r#"{{"kind":"Zone","args":{{"filter":{of}}}}}"#);
        let pump = format!(r#"{{"kind":"Pump","args":{{"power":{count}}}}}"#);
        assert_eq!(on(&pump), None);
        assert_eq!(on(&set).as_deref(), late);
        assert_eq!(on(&count).as_deref(), late);
        let held = |by: &str| {
            format!(
                r#"{{"kind":"CreateContinuousEffect","args":{{"duration":{{"WhileControlled":{{"object":{{"kind":"{by}"}}}}}},"affected":{set}}}}}"#
            )
        };
        assert_eq!(on(&held("Source")), None);
        assert_eq!(on(&held("AbilityController")).as_deref(), late);
    }
}
