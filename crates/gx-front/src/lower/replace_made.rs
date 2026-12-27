//! `gx-front::lower::replace_made`: the one reader of a replacement or prevention
//! effect that a resolving spell or ability makes (CR 611.2, 614.1, 615.1), from the
//! arguments of `Operation::CreateReplacement` to a [`MadeReplacement`].
//!
//! Every part is read by the reader the printed effects use ([`super::replace`]): the
//! recipients, the sources, the change. A part it cannot read answers `None`, so the
//! operation keeps its refusal by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::{change, damage_class, damage_recipients, damage_sources, prevents_all};
use super::{Refusal, args, filter, kind};
use crate::json::Value;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet};
use gx_ir::shield::{DamageClass, MadeChange, MadeEvent, MadeReplacement, MadeTo, RiderThen};
use gx_ir::value::Value as Num;

/// A result id from here up is one no instruction reads.
const UNUSED: u64 = 0x8000_0000;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation `k` of arguments `a` as [`Effect::MakeReplacement`]: a `CreateReplacement`
/// no older lane lowers.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if k != "CreateReplacement" {
        return None;
    }
    match super::lanes::effect(k, a) {
        Some(Ok(e)) => Some(Ok(e)),
        other => made(a)
            .map(|x| Ok(Effect::MakeReplacement(Box::new(x))))
            .or(other),
    }
}

/// The record of the `CreateReplacement` arguments `a`, `None` for a part no reader has.
fn made(a: &Value) -> Option<MadeReplacement> {
    let event = field(a, "event").get("Damage").and_then(damage)?;
    let (once, amount) = limit(field(a, "limit"))?;
    let made = MadeReplacement {
        change: body(field(a, "body"), &event)?,
        event,
        until: until(field(a, "duration"))?,
        once,
        amount,
    };
    // "The next time" serves one source (CR 615.8), so the effect must name it: several that
    // pass a filter may deal damage at once.
    let MadeEvent::Damage { sources, .. } = &made.event;
    (!made.once || matches!(sources, Filter::SameObject(_))).then_some(made)
}

fn until(d: &Value) -> Option<Duration> {
    match d.str() {
        Some("EndOfTurn") => Some(Duration::EndOfTurn),
        _ => None,
    }
}

/// Whether the first use ends it, and the damage it is limited to (CR 615.7, 615.8).
fn limit(l: &Value) -> Option<(bool, Option<Num>)> {
    match l.str() {
        Some("UntilExpired") => Some((false, None)),
        Some("NextOccurrence") => Some((true, None)),
        Some(_) => None,
        None => Some((false, Some(filter::number(l.get("TotalDamage")?).ok()?))),
    }
}

/// "Damage [these sources] would deal to [these]" (CR 120.1, 614.1a).
fn damage(d: &Value) -> Option<MadeEvent> {
    if field(d, "grouping").str() != Some("SourceRecipient")
        || field(d, "subject").str() != Some("Recipient")
    {
        return None;
    }
    Some(MadeEvent::Damage {
        kind: damage_class(d)?,
        sources: damage_sources(d)?,
        to: recipients(field(d, "recipients"))?,
    })
}

/// One object or player the effect names, or whatever passes as the damage would be dealt.
fn recipients(r: &Value) -> Option<MadeTo> {
    if let Some(t) = r.get("Target") {
        return Some(MadeTo::Named(Recipient::Target(
            filter::target_index(t).ok()?,
        )));
    }
    let (objects, players) = damage_recipients(r)?;
    Some(match (objects, players) {
        (Some(Filter::SameObject(o)), None) => MadeTo::Named(Recipient::Objects(ObjSet::One(o))),
        (None, Some(PlayerSet::One(p))) if p != PlayerRef::You => {
            MadeTo::Named(Recipient::Players(PlayerSet::One(p)))
        }
        (objects, players) => MadeTo::Described { objects, players },
    })
}

/// What the body does with the damage, and what follows it (CR 614.1a, 615.5).
fn body(b: &Value, event: &MadeEvent) -> Option<MadeChange> {
    let ins = field(b, "instructions").arr()?;
    let (first, rest) = ins.split_first()?;
    let result = |i: &Value| field(args(i), "result").uint();
    let change = change(first)?;
    if !prevents_all(change) {
        return None;
    }
    let then = match rest {
        [] => None,
        [last] => Some(follow(
            field(args(last), "operation"),
            result(first)?,
            event,
        )?),
        _ => return None,
    };
    // A result something else reads has no place in the row.
    (result(ins.last()?)? >= UNUSED).then_some(MadeChange::Prevent(then))
}

/// "You gain that much life", "put that many +1/+1 counters on it": the operation `op`
/// after a prevention of result `prevented` (CR 615.5).
fn follow(op: &Value, prevented: u64, event: &MadeEvent) -> Option<RiderThen> {
    let much = |n: &Value| kind(n) == Some("Performed") && args(n).uint() == Some(prevented);
    let a = args(op);
    match kind(op)? {
        "GainLife" => {
            let you =
                filter::player_set(field(a, "players")).ok()? == PlayerSet::One(PlayerRef::You);
            (you && much(field(a, "amount"))).then_some(RiderThen::GainLife)
        }
        "PutCounters" => {
            let [p] = field(a, "placements").arr()? else {
                return None;
            };
            let on = field(p, "recipients")
                .get("args")
                .filter(|s| kind(s) == Some("One"))?;
            let on = Recipient::Objects(ObjSet::One(filter::obj_ref(args(on)).ok()?));
            // The count is of all the damage dealt to it at one time (CR 615.5), so a shield
            // against some sources or one kind only has no reading here.
            let MadeEvent::Damage {
                kind: DamageClass::Any,
                sources: Filter::Any,
                to,
            } = event
            else {
                return None;
            };
            let [x, y] = field(field(p, "kind"), "PowerToughness").arr()? else {
                return None;
            };
            (*to == MadeTo::Named(on)
                && much(field(p, "amount"))
                && (x.int(), y.int()) == (Some(1), Some(1))
                && matches!(field(p, "selection"), Value::Null))
            .then_some(RiderThen::PutCounters)
        }
        _ => None,
    }
}
