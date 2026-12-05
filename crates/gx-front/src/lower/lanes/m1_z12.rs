//! `gx-front::lower::lanes::m1_z12`: the M1Z-12 lane's lowering. A filter that
//! asks whether a candidate attacked the ability's controller this combat
//! (CR 508.7a, 506.4) lowers to [`Filter::AttackedControllerThisCombat`]. The
//! release spells it `Condition { Compare { EventHistory { Attack { attackers:
//! SameObject(Candidate), by: null, defenders: Players(One(AbilityController))
//! }, Occurrences, ThisCombat }, GreaterOrEqual, Constant 1 } }`. Exactly that
//! tree lowers; any other measure, window, event shape, count or comparison
//! refuses by shape. The kinds `ObjectFilter::Condition`, `ObjectRef::Candidate`
//! and `HistoryWindow::ThisCombat` are exempted only inside an ability in
//! which every one of them belongs to that one tree ([`exempt`]), so none of
//! them lowers anywhere else. `Matching { Attacking, Zone }` (the attackers
//! among a zone's objects, CR 506.4) lowers to the zone set with `Attacking`
//! added to its filter; any other `Matching` is another lane's or refuses.
//! The history family (`EventHistory`,
//! `Occurrences`) is the damage-history lane's ([`super::m1_s7`]).

use super::super::filter::{and, set as lower_set};
use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none; the
/// three it needs are [`exempt`]ed inside the one shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: an object filter's `Condition`, and the census exemption.
pub const HOOKS: Hooks = Hooks {
    filter: Some(condition),
    set: Some(attackers_of),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `Players(One(AbilityController))`: the ability's controller as the defender.
fn controller_defenders(d: &Value) -> bool {
    let one = at(d, "Players");
    kind(one) == Some("One") && kind(args(one)) == Some("AbilityController")
}

/// The one history event: every attacker is the candidate itself, whoever
/// declared it, at the ability's controller (CR 508.7a).
fn attack(ev: &Value) -> Result<(), String> {
    let a = ev.get("Attack").ok_or_else(|| shape("history event"))?;
    let by_unset = at(a, "by").is_null();
    let attackers = at(a, "attackers");
    let own = kind(attackers) == Some("SameObject") && kind(args(attackers)) == Some("Candidate");
    if by_unset && own && controller_defenders(at(a, "defenders")) {
        Ok(())
    } else {
        Err(shape("history event"))
    }
}

/// "At least one": `Compare { comparison GreaterOrEqual, value Constant 1 }`.
fn at_least_one(t: &Value) -> Result<(), String> {
    let a = args(t);
    let one = kind(at(a, "value")) == Some("Constant") && args(at(a, "value")).int() == Some(1);
    if kind(t) == Some("Compare") && at(a, "comparison").str() == Some("GreaterOrEqual") && one {
        Ok(())
    } else {
        Err(shape("history compare"))
    }
}

/// Checks the whole tree of `Condition`'s argument `c`, naming the first part
/// that is not the one shape.
fn check(c: &Value) -> Result<(), String> {
    let h = at(args(c), "left");
    if kind(c) != Some("Compare") || kind(h) != Some("EventHistory") {
        return Err(shape("history condition"));
    }
    let h = args(h);
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    if at(h, "window").str() != Some("ThisCombat") {
        return Err(shape("history window"));
    }
    attack(at(h, "event"))?;
    at_least_one(at(args(c), "test"))
}

/// An object filter `Condition` of an attack history count.
fn condition(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("Condition") {
        return None;
    }
    let c = args(v);
    // Any other condition is no history count: the shared lowering's refusal.
    if kind(at(args(c), "left")) != Some("EventHistory") {
        return None;
    }
    Some(check(c).map(|()| Filter::AttackedControllerThisCombat))
}

/// `Matching { filter: Attacking, objects: Zone }`: the zone set that passes
/// the zone's own filter and is attacking (CR 506.4).
fn attackers_of(v: &Value) -> Answer<ObjSet> {
    if kind(v) != Some("Matching") {
        return None;
    }
    let m = args(v);
    let (f, z) = (at(m, "filter"), at(m, "objects"));
    if kind(f) != Some("Attacking") || kind(z) != Some("Zone") {
        return None;
    }
    Some(lower_set(z).and_then(|s| match s {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => Ok(ObjSet::Zone {
            zone,
            players,
            filter: and(filter, Filter::Attacking),
        }),
        _ => Err(shape("matching attacking")),
    }))
}

/// Counts in `v`: `Condition` nodes, those that are the one shape, `Candidate`
/// nodes and `ThisCombat` windows.
fn tally(v: &Value, n: &mut [u32; 4]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    match kind(v) {
        Some("Condition") => {
            n[0] += 1;
            n[1] += u32::from(check(args(v)).is_ok());
        }
        Some("Candidate") => n[2] += 1,
        _ => {}
    }
    for (k, x) in members {
        if k == "window" && x.str() == Some("ThisCombat") {
            n[3] += 1;
        }
        tally(x, n);
    }
}

/// Whether kind `k` is one of the three this lane lowers and every use of
/// them in ability `a` is the one shape (CR 508.7a).
fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "ObjectFilter::Condition" | "ObjectRef::Candidate" | "HistoryWindow::ThisCombat"
    ) {
        return false;
    }
    let mut n = [0; 4];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1] && n[2] == n[1] && n[3] == n[1]
}
