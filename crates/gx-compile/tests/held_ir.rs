//! Held-set and next-occurrence delayed-trigger IR refusals (CR 603.7a,
//! 603.7b, 603.7c, 400.7): each appended IR field and variant compiles a
//! hand-built body and refuses by name until the engine and compile lanes
//! build them.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;

fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

fn end_step() -> TriggerEvent {
    TriggerEvent::Step {
        step: Step::End,
        players: PlayerSet::One(PlayerRef::You),
    }
}

/// CR 603.7a, 603.7b: a one-shot `next: true` delayed trigger compiles;
/// a repeating `next: true, once: false` delayed trigger refuses by name.
#[test]
fn a_next_occurrence_delayed_trigger_refuses_by_name() {
    let ok = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: true,
        hold: None,
    })));
    assert_eq!(ok, None);
    let got = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: false,
        next: true,
        hold: None,
    })));
    assert_eq!(
        got.as_deref(),
        Some("engine:delayed trigger next occurrence")
    );
}

/// CR 603.7c: a delayed trigger holding an unsupported set refuses `engine:held set`,
/// and holding `Moved(0)` without a preceding move refuses `compile:this way set`.
#[test]
fn a_held_delayed_trigger_refuses_by_name() {
    let missing = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: false,
        hold: Some(ObjSet::Moved(0)),
    })));
    assert_eq!(missing.as_deref(), Some("compile:this way set"));
    let got = refusal(Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: end_step(),
        body: Body::default(),
        subject: None,
        once: true,
        next: false,
        hold: Some(ObjSet::Found(0)),
    })));
    assert_eq!(got.as_deref(), Some("engine:held set"));
}

/// CR 603.7c, 400.7: reading `ObjSet::Held` in a body refuses by name.
#[test]
fn a_held_set_read_refuses_by_name() {
    let got = refusal(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Held)),
    ));
    assert_eq!(got.as_deref(), Some("engine:held set"));
}
