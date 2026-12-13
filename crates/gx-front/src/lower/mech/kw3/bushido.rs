//! Bushido (CR 702.45a): "Bushido N" means "Whenever this creature blocks or
//! becomes blocked, it gets +N/+N until end of turn." One printed ability
//! with two trigger conditions is two triggered abilities with one body (the
//! anyof split, CR 603.2): a creature blocks and becomes blocked in different
//! combats only (CR 506.4), so no occurrence matches both. Each instance
//! triggers separately (702.45b): each is its own pair. A bushido amount that
//! is not a positive constant ("bushido X") refuses `engine:mechanic Bushido`.
//! The wrong compiles (`cr_compile_kw2b`) drop the "becomes blocked" half or
//! pump by one too few.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet};

/// The abilities a printed bushido ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Bushido") {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i16::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(match n {
        Some(n) if null(x.get("cost")) && null(x.get("filter")) => Ok(bushido(n)),
        _ => Err("engine:mechanic Bushido".to_owned()),
    })
}

/// The two triggers of bushido `n` (CR 702.45a).
fn bushido(n: i16) -> Vec<Ability> {
    let n = if toggle::on("bushido-one-short") {
        n - 1
    } else {
        n
    };
    let me = || Filter::SameObject(ObjRef::Source);
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            changes: vec![Change::Pump {
                power: Amount::Fixed(n),
                // Wrong compile (`cr_702_real_a`): the bonus is power only.
                toughness: Amount::Fixed(if toggle::on("bushido-power-only") {
                    0
                } else {
                    n
                }),
            }],
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
        })],
        ..Default::default()
    };
    let mut out = vec![Ability::Triggered {
        event: TriggerEvent::Blocks(me()),
        body: body.clone(),
    }];
    if !toggle::on("bushido-blocks-only") {
        out.push(Ability::Triggered {
            event: TriggerEvent::BecomesBlocked(me()),
            body,
        });
    }
    out
}
