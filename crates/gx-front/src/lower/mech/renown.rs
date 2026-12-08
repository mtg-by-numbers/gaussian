//! Renown N (CR 702.112a): "Whenever this creature deals combat damage to a
//! player, if it isn't renowned, put N +1/+1 counters on it and it becomes
//! renowned." One printed ability is one trigger: a combat-damage event whose
//! source is this creature, an intervening "if it isn't renowned" (CR 603.4:
//! [`Cond::Renowned`] negated, tested when the damage is dealt and again on
//! resolution, so a second instance already on the stack does nothing,
//! CR 702.112c), N counters, and the designation (CR 702.112b).
//!
//! The wrong compile (`cr_compile_c`) drops the "if", so a renowned creature
//! grows on every hit.

use super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// The mechanic name this module lowers.
pub const NAME: &str = "Renown";

/// The `Renown` arm of [`super::mechanic`]: a constant `1 <= N`, no cost or
/// filter; anything else refuses `engine:mechanic Renown`.
pub(super) fn renown(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v >= 1)
        .ok_or_else(refused)?;
    let mut effects = Vec::with_capacity(3);
    if !toggle::on("renown-if-dropped") {
        effects.push(Effect::Intervening(Cond::Not(Box::new(Cond::Renowned))));
    }
    effects.push(Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        count: Num::Fixed(n),
    });
    effects.push(Effect::BecomeRenowned(ObjSet::One(ObjRef::Source)));
    Ok(Ability::Triggered {
        event: TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::SameObject(ObjRef::Source),
            recipients: Recipients::Players(PlayerSet::All),
            combat_only: true,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        })),
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    })
}
