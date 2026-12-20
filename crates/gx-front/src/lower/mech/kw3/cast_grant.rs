//! Cascade or storm granted to the spells a permanent's controller casts, by a static over the
//! stack's spells (CR 702.85a, 702.40a, 113.10, 613.1f): "Sliver spells you cast have cascade".
//!
//! The grant is one triggered ability of the spell itself, as the printed keyword is (CR 113.7):
//! when its controller casts a spell that passes the static's filter, the keyword's body with the
//! event's spell in place of the source ([`TriggerEvent::CastGiven`], the row the given-cascade
//! static uses). The test "you cast it" of the filter holds of every spell this fires for, so it
//! is dropped (a copy is not cast, CR 707.10); a zone it names, a count of casts, another
//! mechanic or another change keep their refusals (`None`). The grant works from the moment the
//! spell is cast (CR 601.2i, 603.2). Wrong lowerings (scenario mutants): every player's
//! casts, or every spell.

use super::{cascade, trig};
use crate::json::Value;
use crate::lower::{Refusal, args, filter::filter, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};

/// Whether `f` is the zoneless "you cast it" (`Cast { by: you, from: null }`).
fn is_cast_by_you(f: &Value) -> bool {
    let a = args(f);
    kind(f) == Some("Cast")
        && null(a.get("from"))
        && a.get("by")
            .is_some_and(|w| kind(w) == Some("One") && kind(args(w)) == Some("AbilityController"))
}

/// The spells' filter of a static's stack scope, less its "you cast it".
fn spells(f: &Value) -> Option<Result<Filter, Refusal>> {
    if is_cast_by_you(f) {
        return Some(Ok(Filter::Any));
    }
    let parts = (kind(f) == Some("AllOf"))
        .then(|| args(f).arr())
        .flatten()?;
    if parts.iter().filter(|p| is_cast_by_you(p)).count() != 1 {
        return None;
    }
    let rest: Result<Vec<_>, _> = parts
        .iter()
        .filter(|p| !is_cast_by_you(p))
        .map(filter)
        .collect();
    Some(rest.map(Filter::AllOf))
}

/// The abilities of a static giving cascade to spells (a player rule, [`super::cascade_given`])
/// or giving cascade or storm to the stack's spells ([`abilities`]), or `None`.
pub fn given(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    super::cascade_given::abilities(a).or_else(|| abilities(a))
}

/// The abilities a printed static granting cascade or storm to the spells its controller casts
/// lowers to, or `None` when `a` is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let x = args(a);
    if x.get("kind").and_then(Value::str) != Some("Ordinary") {
        return None;
    }
    let objs = x.get("affected")?.get("Objects")?;
    let z = args(objs);
    let stack = kind(objs) == Some("Zone")
        && z.get("kind").and_then(Value::str) == Some("Spell")
        && z.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Stack");
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let m = args(c)
        .get("args")
        .filter(|_| kind(c) == Some("GrantAbility") && kind(args(c)) == Some("Mechanic"))?;
    if !stack || !["amount", "cost", "filter"].iter().all(|k| null(m.get(k))) {
        return None;
    }
    // The ability is the spell's own (CR 113.7), so its source is the spell; the event's spell
    // is the same object, named as the given cascade does.
    let of = ObjRef::EventSubject;
    let body = match m.get("mechanic").and_then(Value::str)? {
        "Cascade" => cascade::body(of),
        "Storm" => trig::storm_body(of),
        _ => return None,
    };
    let sp = spells(z.get("filter")?)?;
    // Wrong lowerings (scenario mutants): every player's casts, or every spell.
    let players = if toggle::on("cast-grant-any-caster") {
        PlayerSet::All
    } else {
        PlayerSet::One(PlayerRef::You)
    };
    if let Err(r) = crate::lower::statics::check_keys(x, &["kind", "affected", "changes"]) {
        return Some(Err(r));
    }
    Some(sp.map(|spells| {
        let spells = if toggle::on("cast-grant-any-spell") {
            Filter::Any
        } else {
            spells
        };
        vec![Ability::Triggered {
            event: TriggerEvent::CastGiven { players, spells },
            body,
        }]
    }))
}
