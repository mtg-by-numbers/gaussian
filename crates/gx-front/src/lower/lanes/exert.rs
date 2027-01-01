//! `gx-front::lower::lanes::exert`: optional attack exert static ability and
//! its linked "when you do" trigger (CR 701.43d, 508.1g, 607.2h).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, ability, args, filter, kind, shape, statics};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::change::Change;
use gx_ir::effect::Body;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

/// Hooks for `PlayerEvent::Exerts` and the exert static.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(exert_event),
    ..Hooks::NONE
};

fn exert_event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let a = v.get("Player")?;
    (a.get("event").and_then(Value::str) == Some("Exerts")).then(|| {
        Ok(TriggerEvent::Exerts {
            players: filter::player_set(a.get("players").unwrap_or(&Value::Null))?,
            objects: filter::filter(a.get("objects").unwrap_or(&Value::Null))?,
        })
    })
}

fn linked_body(payload: &Value) -> Result<Option<Body>, Refusal> {
    if payload.is_null() {
        return Ok(None);
    }
    match kind(payload) {
        Some("Program") => {
            let p = args(payload);
            if p.obj().unwrap_or(&[]).iter().any(|(k, v)| k != "instructions" && !statics::is_inert(v)) {
                return Err(shape("may exert program key"));
            }
            let ins_val = p.get("instructions").filter(|v| v.arr().is_some()).ok_or_else(|| shape("may exert program"))?;
            let effects = if let Some(copy) = crate::lower::player_rule::named::branch(ins_val) {
                let since = crate::fields::mark();
                let res = ability::instructions(copy.arr().unwrap_or(&[]));
                if res.is_ok() {
                    crate::lower::player_rule::named::credited(since, ins_val, &copy);
                }
                res?
            } else if let Some(copy) = crate::lower::player_rule::top::rewrite_branch(p)? {
                let since = crate::fields::mark();
                let rewritten = copy.get("instructions").and_then(Value::arr).unwrap_or(&[]);
                let res = ability::instructions(rewritten);
                if res.is_ok() {
                    crate::fields::read_rewritten(since, p, &copy);
                }
                res?
            } else {
                ability::instructions(ins_val.arr().unwrap_or(&[]))?
            };
            Ok(Some(Body { targets: Vec::new(), effects, ..Body::default() }))
        }
        Some("Ability") => match args(payload) {
            inner if kind(inner) == Some("Spell") => match ability::ability(inner)? {
                Ability::Spell(body) => Ok(Some(body)),
                _ => Err(shape("may exert ability")),
            },
            _ => Err(shape("may exert ability")),
        },
        _ => Err(shape("may exert payload")),
    }
}

/// Lowers `Static(Ordinary, Source, [Rule(MayExert(..))])` to `Rule::MayExert`
/// plus, when present, a linked `TriggerEvent::ExertedAsAttacks` trigger.
pub(crate) fn split(mut a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let body = args(a);
    let [change] = body.get("changes").and_then(Value::arr)? else { return None };
    if body.get("kind").and_then(Value::str) != Some("Ordinary") || kind(change) != Some("Rule") {
        return None;
    }
    let [(k, payload)] = args(change).obj()? else { return None };
    if k != "MayExert" {
        return None;
    }
    crate::fields::read(payload);
    Some((|| {
        if body.obj().unwrap_or(&[]).iter().any(|(k, v)| !matches!(k.as_str(), "affected" | "changes" | "kind") && !statics::is_inert(v)) {
            return Err(shape("may exert static key"));
        }
        if statics::scope(body.get("affected").unwrap_or(&Value::Null))? != Scope::This {
            return Err(shape("may exert scope"));
        }
        let mut out = vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Rule(Box::new(Rule::MayExert))],
            cond: None,
        })];
        if let Some(trig_body) = linked_body(payload)? {
            out.push(Ability::Triggered { event: TriggerEvent::ExertedAsAttacks, body: trig_body });
        }
        Ok(out)
    })())
}

