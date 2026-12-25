//! `gx-front::lower::lanes::sb_trig`: two trigger events the single-blocker
//! census ranked (sb-run4).
//!
//! A trigger on casting a spell that targets this creature (heroic) and one on
//! casting a spell that targets a creature you control (CR 601.2,
//! 115.9b): the release spells the spell filter `TargetsAny(Objects(set))`,
//! alone or as one member of a top-level `AllOf` ("an Aura spell that targets
//! this creature"). The event lowers to [`TriggerEvent::CastTargeting`]: the
//! rest of the spell filter, and the target filter from the set (`One(Source)`
//! is this object, a battlefield `Zone` its filter on the battlefield). A
//! player target (`TargetsAny(Players ..)`), a set of another shape, or a
//! `TargetsAny` under `AnyOf` or `Not` keeps its refusal: the kind
//! `ObjectFilter::TargetsAny` is exempted only inside an ability in which
//! every use of it is one this lane lowers ([`exempt`]).
//!
//! "When this creature is turned face up" (CR 708.8, 702.37e): the release's
//! `Object { event: TurnsFaceUp, objects }` lowers to
//! [`TriggerEvent::TurnedFaceUp`] with the object filter.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`): the face-up
/// event; `ObjectFilter::TargetsAny` is [`exempt`]ed inside the cast shape.
pub const KINDS: &[&str] = &["ObjectEvent::TurnsFaceUp"];

/// This lane's hooks: the two trigger events and the census exemption.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is a `TargetsAny` over objects, the form this lane lowers.
fn targets_objects(v: &Value) -> bool {
    kind(v) == Some("TargetsAny") && kind(args(v)) == Some("Objects")
}

/// The spell filter's `TargetsAny` members this lane lowers: the filter
/// itself, or the members of a top-level `AllOf`; empty for any other shape.
fn lowered_members(spells: &Value) -> Vec<&Value> {
    if targets_objects(spells) {
        return vec![spells];
    }
    if kind(spells) == Some("AllOf") {
        return args(spells)
            .arr()
            .unwrap_or(&[])
            .iter()
            .filter(|m| targets_objects(m))
            .collect();
    }
    Vec::new()
}

/// The `Spell` cast event spec, if `v` is one.
fn spell_cast(v: &Value) -> Option<&Value> {
    v.get("Spell")
        .filter(|p| at(p, "event").str() == Some("Cast"))
}

/// The `Object` turned-face-up event spec, if `v` is one.
fn turns_face_up(v: &Value) -> Option<&Value> {
    v.get("Object")
        .filter(|p| at(p, "event").str() == Some("TurnsFaceUp"))
}

/// The `SpellTargeting` event spec, when uncounted and carrying an object
/// target set that [`target_filter`] lowers (CR 601.2, 115.9b).
fn spell_targeting(v: &Value) -> Option<&Value> {
    let p = v.get("SpellTargeting")?;
    (at(p, "count").is_null() && !at(p, "targets").is_null()).then_some(p)
}

/// Strips top-level `Filter::FaceDown` conjuncts (never under `Not`): CR 708.8
/// guarantees only a face-down permanent can be turned face up, and
/// `EventKind::TurnFaceUp` clears `status::FACE_DOWN` before triggers observe it.
fn strip_face_down(f: Filter) -> Filter {
    // Test-only wrong lowering (CR 708.8): leaves Filter::FaceDown on the
    // TurnedFaceUp trigger, which never matches after TurnFaceUp clears the bit.
    if crate::toggle::on("turned-face-up-keeps-face-down") {
        return f;
    }
    match f {
        Filter::FaceDown => Filter::Any,
        Filter::AllOf(v) => {
            let mut kept: Vec<Filter> = v
                .into_iter()
                .map(strip_face_down)
                .filter(|x| *x != Filter::Any)
                .collect();
            match kept.len() {
                0 => Filter::Any,
                1 => kept.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(kept),
            }
        }
        other => other,
    }
}

/// The two events of this lane; `None` for any other event, and for a cast
/// whose spell filter holds no `TargetsAny` this lane lowers.
fn event(v: &Value) -> Answer<TriggerEvent> {
    if let Some(p) = turns_face_up(v) {
        // Test-only wrong lowering (docs/hld/16-scenarios.md, "Oracle faces").
        if crate::toggle::on("turned-face-up-any-permanent") {
            return Some(Ok(TriggerEvent::TurnedFaceUp(Filter::Any)));
        }
        return Some(
            filter(at(p, "objects"))
                .map(strip_face_down)
                .map(TriggerEvent::TurnedFaceUp),
        );
    }
    if let Some(p) = spell_targeting(v) {
        return Some((|| {
            Ok(TriggerEvent::CastTargeting {
                players: player_set(at(p, "players"))?,
                spells: filter(at(p, "spells"))?,
                targets: target_filter(at(p, "targets"))?,
            })
        })());
    }
    let p = spell_cast(v)?;
    let spells = at(p, "spells");
    let members = lowered_members(spells);
    if members.is_empty() {
        return None;
    }
    let only = members_of(spells).iter().any(single_target);
    Some(cast_targeting(p, spells, &members, only))
}

/// Whether `v` is the `OnStack` member "has exactly one target" (CR 115.9b).
fn single_target(v: &Value) -> bool {
    kind(v) == Some("OnStack") && args(v).str() == Some("SingleTarget")
}

/// The members of a top-level `AllOf` spell filter, else the filter alone.
fn members_of(spells: &Value) -> &[Value] {
    if kind(spells) == Some("AllOf") {
        args(spells).arr().unwrap_or(&[])
    } else {
        std::slice::from_ref(spells)
    }
}

/// "Whenever [players] cast a [spell] that targets [set]" (CR 601.2,
/// 115.9b): one `TargetsAny` member only; with the `OnStack` member "has one
/// target", "that targets only a single [set]" (CR 707.10d).
fn cast_targeting(
    p: &Value,
    spells: &Value,
    members: &[&Value],
    only: bool,
) -> Result<TriggerEvent, Refusal> {
    let [t] = members else {
        return Err(shape("spell targets twice"));
    };
    let targets = target_filter(args(args(t)))?;
    let rest = if targets_objects(spells) {
        Filter::Any
    } else {
        let others: Vec<Filter> = args(spells)
            .arr()
            .unwrap_or(&[])
            .iter()
            .filter(|m| !targets_objects(m) && !single_target(m))
            .map(filter)
            .collect::<Result<_, _>>()?;
        match others.len() {
            0 => Filter::Any,
            1 => others.into_iter().next().unwrap_or(Filter::Any),
            _ => Filter::AllOf(others),
        }
    };
    let players = player_set(at(p, "players"))?;
    Ok(if only {
        TriggerEvent::CastTargetingOnly { players, spells: rest, targets }
    } else {
        TriggerEvent::CastTargeting { players, spells: rest, targets }
    })
}

/// The target objects' filter from the `TargetsAny` set `v`: this object, or
/// battlefield objects passing a filter (CR 115.9b).
pub(super) fn target_filter(v: &Value) -> Result<Filter, Refusal> {
    match set(v)? {
        ObjSet::One(ObjRef::Source) => Ok(Filter::SameObject(ObjRef::Source)),
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Ok(crate::lower::filter::and(
            Filter::Zone(Zone::Battlefield),
            filter,
        )),
        _ => Err(shape("spell targets set")),
    }
}

/// Counts in `v`: `[uses of k, uses this lane lowers]` for `TargetsAny` or `SpellTargeting`.
fn tally(v: &Value, st: bool, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, st, n));
    }
    let Some(members) = v.obj() else { return };
    if st {
        if v.get("SpellTargeting").is_some() {
            n[0] += 1;
            n[1] += u32::from(spell_targeting(v).is_some_and(|p| target_filter(at(p, "targets")).is_ok()));
        }
    } else {
        n[0] += u32::from(kind(v) == Some("TargetsAny"));
        if let Some(p) = spell_cast(v) {
            n[1] += lowered_members(at(p, "spells")).len() as u32;
        }
    }
    members.iter().for_each(|(_, x)| tally(x, st, n));
}

fn exempt(a: &Value, k: &str) -> bool {
    let st = match k {
        "ObjectFilter::OnStack" | "StackTrait::SingleTarget" => return only_exempt(a),
        "ObjectFilter::TargetsAny" => false,
        "EventSpec::SpellTargeting" => true,
        _ => return false,
    };
    let mut n = [0; 2];
    tally(a, st, &mut n);
    n[0] > 0 && n[0] == n[1]
}

/// Uses of `OnStack` in `a` against uses beside a lowered `TargetsAny`: every
/// one must be the `SingleTarget` member of a cast filter this lane lowers.
fn only_exempt(a: &Value) -> bool {
    fn walk(v: &Value, n: &mut [u32; 2]) {
        if let Some(items) = v.arr() {
            items.iter().for_each(|x| walk(x, n));
        }
        let Some(members) = v.obj() else { return };
        n[0] += u32::from(kind(v) == Some("OnStack"));
        if let Some(p) = spell_cast(v) {
            let spells = at(p, "spells");
            if !lowered_members(spells).is_empty() {
                n[1] += members_of(spells).iter().filter(|m| single_target(m)).count() as u32;
            }
        }
        members.iter().for_each(|(_, x)| walk(x, n));
    }
    let mut n = [0; 2];
    walk(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
