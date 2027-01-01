//! `gx-front::lower::again`: a static that makes another ability trigger an
//! additional time (CR 603.2d), the release's `TriggerRule::TriggersAgain`, or
//! that keeps abilities from triggering (CR 101.2, 603.2), its `DoesntTrigger`.
//!
//! The sources are the ability's source objects (`AbilityOf`), their
//! controller included; the cause, when present, lowers as a trigger event or several.
//! Any other trigger rule refuses by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::trigger_event;
use super::filter::{filter, refuse};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::again::TriggersAgain;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// "Ward abilities of [permanents] don't trigger" (the payload `x`; CR 702.21a): a rule about those permanents, asked
/// where such an ability would trigger. `None` for any other rule.
fn no_ward(x: &Value) -> Option<Result<Ability, Refusal>> {
    let never = x.get("rule").and_then(Value::str) == Some("DoesntTrigger");
    let all = x.get("abilities").filter(|a| kind(a) == Some("AllOf"))?;
    let [on, ward, of] = args(all).arr()? else {
        return None;
    };
    let is = |v: &Value, k: &str, what: &str| kind(v) == Some(k) && args(v).str() == Some(what);
    let whole = never
        && null(x.get("cause"))
        && is(on, "OnStack", "Triggered")
        && is(ward, "HasKeywordFamily", "Ward")
        && kind(of) == Some("AbilityOf");
    whole.then(|| {
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: filter(args(of))?,
            }),
            changes: vec![Change::Rule(Box::new(Rule::NoWardTriggers))],
            cond: None,
        }))
    })
}

/// `Ability::TriggerRule` (the payload `x`) as [`Ability::TriggersAgain`], or as a rule about ward ([`no_ward`]).
pub(super) fn ability(x: &Value) -> Result<Ability, Refusal> {
    if let Some(r) = no_ward(x) {
        return r;
    }
    let never = match x.get("rule").and_then(Value::str) {
        Some("TriggersAgain") => false,
        Some("DoesntTrigger") => true,
        other => return Err(format!("TriggerRule::{}", other.unwrap_or("?"))),
    };
    let a = x
        .get("abilities")
        .ok_or_else(|| shape("trigger rule abilities"))?;
    let sources = if never && null(Some(a)) {
        Filter::Any
    } else {
        sources(a)?
    };
    let causes = match x.get("cause") {
        // Engine point (CR 603.2d): the cause is not read.
        _ if crate::toggle::on("extra-trigger-cause-dropped") => Vec::new(),
        c if null(c) => Vec::new(),
        Some(c) => causes(c)?,
        None => Vec::new(),
    };
    Ok(Ability::TriggersAgain(Box::new(TriggersAgain {
        causes,
        sources,
        never,
        condition: None,
        granted: false,
    })))
}

/// A rule of more triggers that an attached object has from its Aura or Equipment (CR 603.2d): lowers the granted
/// `TriggerRule` into a `TriggersAgain` row gated on being attached, with `Source` retargeted to
/// `AttachedToSource`.
pub(super) fn granted_to_attached(listed: &[Value]) -> Option<Result<Ability, Refusal>> {
    let [one] = listed else {
        return None;
    };
    if kind(one) != Some("GrantAbility") || kind(args(one)) != Some("TriggerRule") {
        return None;
    }
    Some(ability(args(args(one))).and_then(|ab| {
        let Ability::TriggersAgain(mut t) = ab else {
            return Err(shape("granted trigger rule"));
        };
        retarget_source(&mut t.sources);
        t.condition = Some(StaticCond::SourceMatches(Box::new(Filter::IsAttached)));
        t.granted = true;
        Ok(Ability::TriggersAgain(t))
    }))
}

/// Source-object filter of `TriggerRule::abilities`: either `AbilityOf(f)` or an `AnyOf` combining
/// `AbilityOf` and "an emblem you own" (`AllOf([OnStack("OfEmblem"), ControlledBy(AbilityController)])`).
fn sources(a: &Value) -> Result<Filter, Refusal> {
    if kind(a) == Some("AnyOf")
        && let Some(items) = args(a).arr()
        && !items.is_empty()
    {
        let branches = items
            .iter()
            .map(source_branch)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Filter::AnyOf(branches));
    }
    source_branch(a)
}

fn source_branch(a: &Value) -> Result<Filter, Refusal> {
    if let Some(f) = emblem_of_you(a) {
        return Ok(f);
    }
    let Filter::AbilityOf(s) = filter(a)? else {
        return refuse("ObjectFilter", a);
    };
    Ok(*s)
}

/// Matches `AllOf([OnStack("OfEmblem"), ControlledBy(One(AbilityController))])` in either order
/// (CR 114.2: an emblem in the command zone owned by you).
fn emblem_of_you(a: &Value) -> Option<Filter> {
    let items = (kind(a) == Some("AllOf")).then(|| args(a).arr())??;
    let [x, y] = items else {
        return None;
    };
    let is_emblem = |v: &Value| kind(v) == Some("OnStack") && args(v).str() == Some("OfEmblem");
    let is_you = |v: &Value| {
        kind(v) == Some("ControlledBy")
            && kind(args(v)) == Some("One")
            && kind(args(args(v))) == Some("AbilityController")
    };
    ((is_emblem(x) && is_you(y)) || (is_emblem(y) && is_you(x))).then(|| {
        Filter::AllOf(vec![
            Filter::Zone(Zone::Command),
            Filter::Owner(Relation::You),
        ])
    })
}

fn retarget_source(f: &mut Filter) {
    match f {
        Filter::SameObject(ObjRef::Source) => *f = Filter::SameObject(ObjRef::AttachedToSource),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter_mut().for_each(retarget_source),
        Filter::Not(inner) => retarget_source(inner),
        _ => {}
    }
}

/// The events a cause names: one, or each of "casting or copying a spell" (CR 603.2d, 707.10). Alternatives that
/// one occurrence could match both of would count it twice, so they refuse.
fn causes(c: &Value) -> Result<Vec<TriggerEvent>, Refusal> {
    let Some(alts) = c.get("AnyOf").and_then(Value::arr) else {
        return Ok(vec![trigger_event(c)?]);
    };
    let all = alts
        .iter()
        .map(trigger_event)
        .collect::<Result<Vec<_>, _>>()?;
    let twice = |i: usize, a| all.iter().skip(i + 1).any(|b| super::anyof::overlap(a, b));
    if all.iter().enumerate().any(|(i, a)| twice(i, a)) {
        return Err(shape("trigger rule causes that overlap"));
    }
    Ok(all)
}

/// A continuous effect that makes a triggered ability of its one target trigger an additional time
/// while the source remains tapped (CR 603.2d, 611.2b): `CreateTriggerRule` with `rule`
/// `TriggersAgain`, `abilities` `AbilityOf(SameObject(Target 0))`, and `duration` `WhileMatches
/// { object: Source, filter: Tapped }`. Any other shape refuses by name.
pub(super) fn effect(a: &Value) -> Result<Effect, Refusal> {
    super::statics::check_keys(a, &["rule", "abilities", "duration"])?;
    if a.get("rule").and_then(Value::str) != Some("TriggersAgain") {
        return Err("TriggerRule::?".to_owned());
    }
    let d = a.get("duration").unwrap_or(&Value::Null);
    if !super::effects::while_source_tapped(d) {
        return Err(shape("trigger rule duration"));
    }
    let duration =
        super::effects::while_duration(d).ok_or_else(|| shape("trigger rule duration"))?;
    if duration != Duration::WhileSourceTapped {
        return Err(shape("trigger rule duration"));
    }
    let ab = a
        .get("abilities")
        .ok_or_else(|| shape("trigger rule abilities"))?;
    let same = sources(ab)?;
    if same != Filter::SameObject(ObjRef::Target(0)) {
        return Err(shape("trigger rule abilities"));
    }
    let x = TriggersAgain {
        causes: Vec::new(),
        sources: same,
        never: false,
        condition: None,
        granted: false,
    };
    Ok(Effect::Continuous(Continuous {
        duration,
        changes: vec![Change::Rule(Box::new(Rule::TriggersAgain(Box::new(x))))],
        on: Recipient::Target(0),
    }))
}
