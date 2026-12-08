//! A live continuous effect on exactly one designated object lowers as a
//! snapshot one (CR 611.2c): the set is that one object either way, so the
//! effect is the same. A live effect on any other set still refuses
//! `EffectEvaluation::LiveObjects`. Invented shapes only.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::Continuous;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::effects::{effect, effects_of};

const SOURCE: &str = r#"{"kind":"One","args":{"kind":"Source"}}"#;
const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const ALL_CREATURES: &str = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},
    "kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}"#;

/// "<objects> can't be blocked this turn", read as `evaluation`.
fn cant_be_blocked(objects: &str, evaluation: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":"EndOfTurn","evaluation":"{evaluation}",
            "affected":{{"Objects":{objects}}},
            "changes":[{{"kind":"Rule","args":{{"Prohibit":{{"BeBlocked":"Any"}}}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn rule() -> Vec<Change> {
    vec![Change::Rule(Box::new(Rule::CantBeBlocked))]
}

/// One live target: the same effect as the snapshot one, on target 0.
#[test]
fn live_one_target_lowers_as_a_snapshot() {
    let want = Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: rule(),
        on: Recipient::Target(0),
    });
    let live = cant_be_blocked(TARGET, "LiveObjects");
    assert_eq!(effect(&live), Ok(want.clone()));
    assert_eq!(effects_of(&live), Ok(vec![want.clone()]));
    let snap = cant_be_blocked(TARGET, "Snapshot");
    assert_eq!(effect(&snap), Ok(want));
}

/// The source itself, live: the same effect as the snapshot one.
#[test]
fn live_source_lowers_as_a_snapshot() {
    let want = Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: rule(),
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    });
    let live = cant_be_blocked(SOURCE, "LiveObjects");
    assert_eq!(effect(&live), Ok(want.clone()));
    assert_eq!(effects_of(&live), Ok(vec![want]));
}

/// A live effect on a set (not one designated object) that changes a
/// characteristic still refuses: CR 611.2c locks its set.
#[test]
fn live_set_with_a_pump_still_refuses() {
    let live = parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":"EndOfTurn","evaluation":"LiveObjects",
            "affected":{{"Objects":{ALL_CREATURES}}},
            "changes":[{{"kind":"Pump","args":{{"power":{{"kind":"Constant","args":1}},
                "toughness":{{"kind":"Constant","args":1}}}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses");
    let refusal = "EffectEvaluation::LiveObjects".to_string();
    assert_eq!(effect(&live), Err(refusal.clone()));
    assert_eq!(effects_of(&live), Err(refusal));
}
