//! "At the beginning of each of your main phases" (CR 505.1, 603.2): the
//! `TurnPoint::MainPhaseBegins` point lowers to two triggered abilities with
//! one body, one for the precombat main phase and one for the postcombat main
//! phase (the two steps never share an occurrence, CR 603.2c).

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::effect::Body;
use gx_front::json::{Value, parse};
use gx_front::lower::anyof;

const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw",
    "args":{"players":{"kind":"All"},"amount":{"kind":"Constant","args":1}}}}}]}"#;

fn trigger(point: &str) -> Value {
    let s = format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
            "announcement":{{"modes":null,"targets":[]}},"body":{BODY},
            "event":{{"Turn":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
            "point":"{point}"}}}}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The steps of the triggered abilities `a` lowers to, with their bodies.
fn lowered(a: &Value) -> Vec<(Step, Body)> {
    anyof::abilities(a)
        .expect("taken by the anyof family")
        .expect("lowers")
        .into_iter()
        .map(|x| match x {
            Ability::Triggered {
                event: TriggerEvent::Step { step, .. },
                body,
            } => (step, body),
            other => panic!("a step trigger, got {other:?}"),
        })
        .collect()
}

#[test]
fn each_main_phase_is_both_main_phases() {
    let abs = lowered(&trigger("MainPhaseBegins"));
    assert_eq!(abs.len(), 2);
    assert_eq!(abs[0].0, Step::PrecombatMain);
    assert_eq!(abs[1].0, Step::PostcombatMain);
    assert_eq!(abs[0].1, abs[1].1);
}

#[test]
fn a_single_main_phase_point_is_not_taken() {
    assert!(anyof::abilities(&trigger("FirstMainPhaseBegins")).is_none());
}
