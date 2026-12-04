//! A continuous effect whose duration is `Indefinite` lowers with
//! `Duration::Indefinite` (CR 611.2a-b); another duration still refuses by name.
//! Invented shapes only.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::effects::{effect, effects_of};

const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;

fn cant_be_blocked(duration: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":{duration},"evaluation":"Snapshot",
            "affected":{{"Objects":{TARGET}}},
            "changes":[{{"kind":"Rule","args":{{"Prohibit":{{"BeBlocked":"Any"}}}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

#[test]
fn indefinite_lowers_with_its_duration() {
    let want = Effect::Continuous(Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::Rule(Box::new(Rule::CantBeBlocked))],
        on: Recipient::Target(0),
    });
    let v = cant_be_blocked(r#""Indefinite""#);
    assert_eq!(effect(&v), Ok(want.clone()));
    assert_eq!(effects_of(&v), Ok(vec![want]));
}

#[test]
fn another_duration_still_refuses_by_name() {
    let v = cant_be_blocked(r#"{"UntilYourNextTurn":null}"#);
    let refusal = "Duration::UntilYourNextTurn".to_string();
    assert_eq!(effect(&v), Err(refusal.clone()));
    assert_eq!(effects_of(&v), Err(refusal));
}
