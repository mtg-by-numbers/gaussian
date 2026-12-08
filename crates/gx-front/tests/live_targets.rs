//! A live continuous effect on a set made only of designated objects (the
//! targets of the ability: "target creature and target creature", "those
//! creatures") lowers as a snapshot one (CR 611.2c): targets are fixed as the
//! ability is put on the stack (CR 115.1, 601.2c), so both name the same
//! objects. Any other live set still refuses `EffectEvaluation::LiveObjects`.
//! Invented shapes only.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::Continuous;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::effects::{effect, effects_of};

const T0: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
const T1: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":1,"index":0}}}"#;
const SLOT0: &str = r#"{"kind":"Targets","args":0}"#;
const ALL_CREATURES: &str = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},
    "kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}"#;

fn union(arms: &[&str]) -> String {
    format!(r#"{{"kind":"Union","args":[{}]}}"#, arms.join(","))
}

/// "<objects> can't block this turn", read as `evaluation`.
fn cant_block(objects: &str, evaluation: &str) -> Value {
    parse(
        format!(
            r#"{{"source":{{"kind":"Source"}},"duration":"EndOfTurn","evaluation":"{evaluation}",
            "affected":{{"Objects":{objects}}},
            "changes":[{{"kind":"Rule","args":{{"Prohibit":{{"Block":{{"kind":"Any"}}}}}}}}]}}"#
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn on(slot: u8) -> Effect {
    Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![Change::Rule(Box::new(Rule::CantBlock))],
        on: Recipient::Target(slot),
    })
}

/// The targets of slot 0, live: the same effect as the snapshot one.
#[test]
fn live_slot_targets_lower_as_a_snapshot() {
    let live = cant_block(SLOT0, "LiveObjects");
    assert_eq!(effect(&live), Ok(on(0)));
    assert_eq!(effects_of(&live), Ok(vec![on(0)]));
    assert_eq!(effect(&cant_block(SLOT0, "Snapshot")), Ok(on(0)));
}

/// Two targets, live: one effect on each, as the snapshot union gives.
#[test]
fn live_union_of_targets_lowers_as_a_snapshot() {
    let set = union(&[T0, T1]);
    let live = cant_block(&set, "LiveObjects");
    assert_eq!(effects_of(&live), Ok(vec![on(0), on(1)]));
    assert_eq!(effects_of(&live), effects_of(&cant_block(&set, "Snapshot")));
}

/// A live effect on any other set still refuses, a union with one such arm
/// and an empty union included.
#[test]
fn a_live_set_that_is_not_designated_still_refuses() {
    let refusal = "EffectEvaluation::LiveObjects".to_string();
    for set in [union(&[T0, ALL_CREATURES]), union(&[])] {
        let live = cant_block(&set, "LiveObjects");
        assert_eq!(effects_of(&live), Err(refusal.clone()), "{set}");
        assert_eq!(effect(&live), Err(refusal.clone()), "{set}");
    }
}

/// A rules-only effect over a filtered battlefield set, live, is read at each
/// check, not locked as it resolves (CR 611.2c): it lowers to
/// `Recipient::Live`, and the snapshot reading of the same text stays locked.
#[test]
fn a_live_rules_effect_over_a_filtered_set_is_live() {
    let live = cant_block(ALL_CREATURES, "LiveObjects");
    let want = |on| {
        Effect::Continuous(Continuous {
            duration: gx_ir::continuous::Duration::EndOfTurn,
            changes: vec![Change::Rule(Box::new(Rule::CantBlock))],
            on,
        })
    };
    let set = || match effect(&cant_block(ALL_CREATURES, "Snapshot")) {
        Ok(Effect::Continuous(Continuous {
            on: Recipient::Objects(s),
            ..
        })) => s,
        other => panic!("{other:?}"),
    };
    assert_eq!(effect(&live), Ok(want(Recipient::Live(set()))));
    assert_eq!(effects_of(&live), Ok(vec![want(Recipient::Live(set()))]));
    assert_eq!(
        effect(&cant_block(ALL_CREATURES, "Snapshot")),
        Ok(want(Recipient::Objects(set())))
    );
}
