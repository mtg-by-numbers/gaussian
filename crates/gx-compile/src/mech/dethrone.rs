//! `gx-compile::mech::dethrone`: dethrone (CR 702.105a) as a triggered
//! ability row.
//!
//! "Whenever this creature attacks the player with the most life or tied for
//! most life, put a +1/+1 counter on this creature." The row is
//! `Attacks(this)` with the leading condition `Intervening(OnEvent(
//! DefenderHasMostLife))`, tested when the attack is declared
//! ([`cond::DEFENDER_MOST_LIFE`](gx_prog::spell::cond)), and one
//! `AddCounters` of `PlusOne` on the source. Every instance is its own row,
//! so each triggers separately (CR 702.105b). Design:
//! [10 combat](../../../../docs/hld/10-combat.md).

use crate::filter::{Refusal, Subtypes};
use crate::layout::{Row, TriggerRow, trigger_row};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::spell::MAX_TRIGGERS;

/// Pushes one dethrone trigger onto `row`.
pub(crate) fn keyword(row: &mut Row, st: &Subtypes) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 702.105a): dethrone is dropped.
    if crate::toggle::on("dethrone-not-compiled") {
        return Ok(());
    }
    if row.triggers.len() == usize::from(MAX_TRIGGERS) {
        return Err("engine:triggers per face".into());
    }
    row.triggers.push(trigger(st)?);
    Ok(())
}

/// The trigger itself, whose source is the creature that has it, printed or granted (CR 113.10b).
pub(crate) fn trigger(st: &Subtypes) -> Result<TriggerRow, Refusal> {
    let event = TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source));
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(Cond::OnEvent(Box::new(Cond::DefenderHasMostLife))),
            Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
                // The wrong compile puts two counters (CR 702.105a).
                count: Value::Fixed(1 + i32::from(crate::toggle::on("dethrone-two-counters"))),
            },
        ],
        ..Body::default()
    };
    trigger_row(&event, &body, st)
}
