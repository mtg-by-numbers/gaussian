//! `gx-front::lower::lanes::m1_z12`: candidate event-history object filters
//! (M1Z-12 and #3607).
//!
//! - Whether a candidate attacked the ability's controller this combat
//!   (CR 508.7a, 506.4) lowers to [`Filter::AttackedControllerThisCombat`]:
//!   `Condition { Compare { EventHistory { Attack { attackers:
//!   SameObject(Candidate), by: null, defenders: Players(One(AbilityController))
//!   }, Occurrences, ThisCombat }, GreaterOrEqual, Constant 1 } }`.
//! - Whether a candidate entered the battlefield this turn (CR 400.7, 403.4)
//!   lowers to [`Filter::EnteredThisTurn`] (or its `Filter::Not` when wrapped
//!   in `Condition::Not`): `ZoneChange { from: null, objects:
//!   SameObject(Candidate), to: Battlefield }`, `Occurrences`, `ThisTurn`, `>= 1`.
//! - Whether a candidate was dealt damage this turn (CR 120.3, 120.3d, 701.15a)
//!   lowers to [`Filter::WasDealtDamageThisTurn`] (or its `Filter::Not` when
//!   wrapped in `Condition::Not`): `Damage { grouping: SourceRecipient, kind:
//!   Any, recipients: Objects(SameObject(Candidate)), source_kind: Any,
//!   sources: Any, subject: Recipient }`, `Occurrences`, `ThisTurn`, `>= 1`.
//! - Whether a candidate attacked this turn (CR 508.6) lowers to
//!   [`Filter::AttackedThisTurn`] (or its `Filter::Not` when wrapped in
//!   `Condition::Not`): `Object { event: Attacks, objects: SameObject(Candidate)
//!   }`, `Occurrences`, `ThisTurn`, `>= 1`.
//! - Whether a candidate permanent dealt damage this turn (CR 120.2a, 120.3)
//!   lowers to [`Filter::DealtDamageThisTurn`] (or its `Filter::Not` when
//!   wrapped in `Condition::Not`): `Damage { grouping: SourceRecipient, kind:
//!   Any, recipients: Any, source_kind: Permanent, sources:
//!   SameObject(Candidate), subject: Source }`, `Occurrences`, `ThisTurn`, `>= 1`.
//! - Whether a candidate permanent dealt damage to "you", an opponent or a player
//!   this turn (CR 120.3a, 102.2), any damage or combat damage only (CR 510.2),
//!   lowers to [`Filter::DealtDamageToPlayer`] (an `AnyOf` of "you" and "an
//!   opponent" for every player): the same `Damage` tree with `recipients:
//!   Players(..)`.
//!
//! Exactly these trees lower; any other measure, window, event shape, count or
//! comparison refuses by shape. `ObjectFilter::Condition` and
//! `ObjectRef::Candidate` are exempted only inside an ability where every
//! occurrence belongs to one of these trees, and `HistoryWindow::ThisCombat`
//! only when every `ThisCombat` window belongs to the attack-controller shape
//! ([`exempt`]). A candidate tree that does not lower refuses under its form's
//! name, `shape:candidate <form>` ([`named`]), not as the bare kind. `Matching { Attacking, Zone }` (CR 506.4) lowers to the zone
//! set with `Attacking` added to its filter. The history family
//! (`EventHistory`, `Occurrences`, `ThisTurn`) is the damage-history lane's
//! ([`super::m1_s7`]).

use super::super::filter::{and, player_set, relation_of, set as lower_set};
use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Relation};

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

/// Exact object key check: refuses unexpected schema fields rather than
/// ignoring them.
fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// Whether `v` is `SameObject(Candidate)` (CR 115.1).
fn same_candidate(v: &Value) -> bool {
    keys(v, &["kind", "args"])
        && kind(v) == Some("SameObject")
        && keys(args(v), &["kind"])
        && kind(args(v)) == Some("Candidate")
}

/// Whether `v` is `SameObject(Source)` (CR 113.7).
fn same_source(v: &Value) -> bool {
    keys(v, &["kind", "args"])
        && kind(v) == Some("SameObject")
        && keys(args(v), &["kind"])
        && kind(args(v)) == Some("Source")
}

/// Whether `v` is `SameObject(AttachedTo(Source))` (CR 301.5): the object the
/// ability's source is attached to.
fn same_attached_source(v: &Value) -> bool {
    let a = args(v);
    keys(v, &["kind", "args"])
        && kind(v) == Some("SameObject")
        && keys(a, &["kind", "args"])
        && kind(a) == Some("AttachedTo")
        && keys(args(a), &["kind"])
        && kind(args(a)) == Some("Source")
}

/// Whether `v` is `SameObject(EventSubject)` (CR 603.2).
fn same_event_subject(v: &Value) -> bool {
    keys(v, &["kind", "args"])
        && kind(v) == Some("SameObject")
        && keys(args(v), &["kind"])
        && kind(args(v)) == Some("EventSubject")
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

/// `ZoneChange { from: null, objects: SameObject(Candidate), to: Battlefield }`
/// (CR 400.7, 403.4).
fn entered_this_turn(z: &Value) -> Result<(Filter, bool), String> {
    if !keys(z, &["from", "objects", "to"]) {
        return Err(shape("history event"));
    }
    let from_unset = at(z, "from").is_null();
    let to_bf = at(z, "to").str() == Some("Battlefield");
    if from_unset && to_bf && same_candidate(at(z, "objects")) {
        Ok((
            Filter::EnteredThisTurn,
            crate::toggle::on("entered-this-turn-filter-inverted"),
        ))
    } else {
        Err(shape("history event"))
    }
}

/// `Object { event: Attacks, objects: SameObject(Candidate) }` (CR 508.6).
fn attacked_this_turn(o: &Value) -> Result<(Filter, bool), String> {
    if !keys(o, &["event", "objects"]) {
        return Err(shape("history event"));
    }
    if at(o, "event").str() == Some("Attacks") && same_candidate(at(o, "objects")) {
        Ok((
            Filter::AttackedThisTurn,
            crate::toggle::on("attacked-this-turn-filter-inverted"),
        ))
    } else {
        Err(shape("history event"))
    }
}

/// Candidate-relative `Damage` this-turn history events:
/// - `subject: Recipient`, `source_kind: Any`, `sources: Any`, `recipients:
///   Objects(SameObject(Candidate))` → [`Filter::WasDealtDamageThisTurn`]
///   (CR 120.3, 120.3d, 701.15a).
/// - `subject: Source`, `source_kind: Permanent`, `sources:
///   SameObject(Candidate)`, `recipients: Any` → [`Filter::DealtDamageThisTurn`]
///   (CR 120.2a, 120.3).
fn damage_this_turn(d: &Value) -> Result<(Filter, bool), String> {
    if !keys(
        d,
        &[
            "grouping",
            "kind",
            "recipients",
            "source_kind",
            "sources",
            "subject",
        ],
    ) {
        return Err(shape("history event"));
    }
    if at(d, "grouping").str() != Some("SourceRecipient") {
        return Err(shape("history event"));
    }
    let src_kind = at(d, "source_kind").str();
    let sources = at(d, "sources");
    let rec = at(d, "recipients");
    if at(d, "subject").str() == Some("Source") && keys(rec, &["Players"]) {
        return player_damage(d, src_kind, sources, rec);
    }
    if at(d, "kind").str() != Some("Any") {
        return Err(shape("history event"));
    }
    match at(d, "subject").str() {
        Some("Recipient") => damaged_candidate(src_kind, sources, rec),
        Some("Source") => dealt_by_candidate(src_kind, sources, rec),
        _ => Err(shape("history event")),
    }
}

/// `subject: Recipient`, `recipients: Objects(SameObject(Candidate))`: the
/// candidate was dealt damage this turn, by anything, by the ability's source
/// (CR 120.3, 603.10a) or by the object it is attached to (CR 301.5).
fn damaged_candidate(
    src_kind: Option<&str>,
    sources: &Value,
    rec: &Value,
) -> Result<(Filter, bool), String> {
    let rec_obj = keys(rec, &["Objects"]) && rec.get("Objects").is_some_and(same_candidate);
    if !rec_obj {
        return Err(shape("history event"));
    }
    let any_src = keys(sources, &["kind"]) && kind(sources) == Some("Any");
    if src_kind == Some("Any") && any_src {
        Ok((
            Filter::WasDealtDamageThisTurn,
            crate::toggle::on("was-dealt-damage-this-turn-filter-inverted"),
        ))
    } else if src_kind == Some("Permanent") && same_source(sources) {
        Ok((Filter::WasDealtDamageBy(ObjRef::Source), false))
    } else if src_kind == Some("Permanent") && same_attached_source(sources) {
        Ok((Filter::WasDealtDamageBy(ObjRef::AttachedToSource), false))
    } else {
        Err(shape("history event"))
    }
}

/// `subject: Source`, `sources: SameObject(Candidate)`: the candidate dealt damage
/// this turn, to anything (CR 120.2a, 120.3) or to the event's object (CR 603.2).
fn dealt_by_candidate(
    src_kind: Option<&str>,
    sources: &Value,
    rec: &Value,
) -> Result<(Filter, bool), String> {
    if src_kind != Some("Permanent") || !same_candidate(sources) {
        return Err(shape("history event"));
    }
    if rec.str() == Some("Any") {
        Ok((
            Filter::DealtDamageThisTurn,
            crate::toggle::on("dealt-damage-this-turn-filter-inverted"),
        ))
    } else if keys(rec, &["Objects"]) && rec.get("Objects").is_some_and(same_event_subject) {
        Ok((Filter::DealtDamageTo(ObjRef::EventSubject), false))
    } else {
        Err(shape("history event"))
    }
}

/// `subject: Source`, `sources: SameObject(Candidate)`, `recipients: Players(..)`:
/// the candidate dealt damage to "you", an opponent or a player this turn
/// (CR 120.3a, 102.2), any kind or combat only (CR 510.2). "A player" is the
/// `AnyOf` "you" and "an opponent".
fn player_damage(
    d: &Value,
    src_kind: Option<&str>,
    sources: &Value,
    rec: &Value,
) -> Result<(Filter, bool), String> {
    let combat = match at(d, "kind").str() {
        Some("Any") => false,
        Some("Combat") => true,
        _ => return Err(shape("history event")),
    };
    if src_kind != Some("Permanent") || !same_candidate(sources) {
        return Err(shape("history event"));
    }
    let p = at(rec, "Players");
    let to = |players| Filter::DealtDamageToPlayer { players, combat };
    let exact = match kind(p) {
        Some("All") => keys(p, &["kind"]),
        Some("One" | "OpponentsOf") => keys(p, &["kind", "args"]) && keys(args(p), &["kind"]),
        _ => false,
    };
    let f = match exact.then(|| player_set(p).ok()).flatten() {
        Some(PlayerSet::All) => Filter::AnyOf(vec![to(Relation::You), to(Relation::Opponent)]),
        Some(ps) => match relation_of(ps) {
            // Engine point (CR 102.2): wrong, "an opponent" reads the controller's own seat.
            Some(Relation::Opponent) if !crate::toggle::on("player-damage-opponent-as-you") => {
                to(Relation::Opponent)
            }
            Some(Relation::You | Relation::Opponent) => to(Relation::You),
            _ => return Err(shape("history event")),
        },
        None => return Err(shape("history event")),
    };
    // Engine point (CR 510.2): wrong, a combat-only read counts every damage.
    let f = match (f, crate::toggle::on("player-damage-combat-dropped")) {
        (Filter::DealtDamageToPlayer { players, .. }, true) => {
            Filter::DealtDamageToPlayer { players, combat: false }
        }
        (f, _) => f,
    };
    Ok((f, false))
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

/// Checks the whole tree of `Condition`'s argument `c`, returning the lowered
/// filter and whether it consumed a `HistoryWindow::ThisCombat` window.
fn check(c: &Value) -> Result<(Filter, bool), String> {
    let (neg, inner) = if kind(c) == Some("Not") {
        (true, args(c))
    } else {
        (false, c)
    };
    let h = at(args(inner), "left");
    if kind(inner) != Some("Compare") || kind(h) != Some("EventHistory") {
        return Err(shape("history condition"));
    }
    let h = args(h);
    if !keys(h, &["event", "measure", "window"]) {
        return Err(shape("history event"));
    }
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    let ev = at(h, "event");
    let (base, flip, this_combat) = match at(h, "window").str() {
        Some("ThisCombat") if !neg => {
            attack(ev)?;
            (Filter::AttackedControllerThisCombat, false, true)
        }
        Some("ThisTurn") => {
            if keys(ev, &["ZoneChange"])
                && let Some(z) = ev.get("ZoneChange")
            {
                let (f, flip) = entered_this_turn(z)?;
                (f, flip, false)
            } else if keys(ev, &["Damage"])
                && let Some(d) = ev.get("Damage")
            {
                let (f, flip) = damage_this_turn(d)?;
                (f, flip, false)
            } else if keys(ev, &["Object"])
                && let Some(o) = ev.get("Object")
            {
                let (f, flip) = attacked_this_turn(o)?;
                (f, flip, false)
            } else {
                return Err(shape("history event"));
            }
        }
        _ => return Err(shape("history window")),
    };
    at_least_one(at(args(inner), "test"))?;
    let f = if neg ^ flip {
        Filter::Not(Box::new(base))
    } else {
        base
    };
    Ok((f, this_combat))
}

/// Whether `v` holds `ObjectRef::Candidate` anywhere.
fn has_candidate(v: &Value) -> bool {
    kind(v) == Some("Candidate")
        || v.arr().is_some_and(|a| a.iter().any(has_candidate))
        || v.obj().is_some_and(|m| m.iter().any(|(_, x)| has_candidate(x)))
}

/// The form name of one history event of a candidate condition that [`check`]
/// refuses (CR 109.1, 115.1). An event that lowers with a wrong count,
/// comparison, polarity or window is `other`.
fn form(ev: &Value, window: &str, measure: &str) -> &'static str {
    let (key, body) = match ev.obj() {
        Some([(k, b)]) => (k.as_str(), b),
        _ => return "other",
    };
    let sub = at(body, "event").str().unwrap_or("");
    let turn = window == "ThisTurn";
    if key == "Damage" {
        let lowers = turn && damage_this_turn(body).is_ok();
        return match () {
            () if measure != "Occurrences" => "damage amount",
            () if lowers => "other",
            () if window == "ThisGame" => "damage this game",
            () if matches!(at(body, "kind").str(), Some("Noncombat" | "Excess" | "Combat")) => {
                "damage kind"
            }
            () => "damage pair",
        };
    }
    match (key, sub, window) {
        ("Pair", "Blocks" | "BecomesBlockedBy", "ThisTurn") | ("Object", "BecomesBlocked", "ThisTurn") => {
            "block pair this turn"
        }
        ("Pair", "BecomesBlockedBy", "ThisCombat") => "blocked by this combat",
        ("Pair", "Crews" | "Saddles", _) => "crewed or saddled",
        ("Object", "Attacks" | "Blocks", "ThisCombat") => "attacked or blocked this combat",
        ("Spell", "Cast", _) => "cast this turn",
        ("Counters", _, _) => "counters this turn",
        _ => "other",
    }
}

/// The names of the candidate trees of ability `a` that [`check`] does not
/// lower, one `shape:candidate <form>` string per form, sorted. `None` when
/// some `Condition` is not about the candidate (the kind stays refused); an
/// empty list when every tree lowers, which is [`exempt`] (CR 109.1, 115.1).
pub(crate) fn named(a: &Value) -> Option<Vec<String>> {
    fn walk(v: &Value, out: &mut std::collections::BTreeSet<&'static str>) -> bool {
        if let Some(items) = v.arr() {
            return items.iter().all(|x| walk(x, out));
        }
        let Some(members) = v.obj() else {
            return true;
        };
        if kind(v) == Some("Condition") && !one(args(v), out) {
            return false;
        }
        members.iter().all(|(_, x)| walk(x, out))
    }
    // One `Condition`'s tree: false when it is not about the candidate.
    fn one(c: &Value, out: &mut std::collections::BTreeSet<&'static str>) -> bool {
        let inner = if kind(c) == Some("Not") { args(c) } else { c };
        let left = at(args(inner), "left");
        if kind(inner) != Some("Compare") || !has_candidate(c) {
            return false;
        }
        match kind(left) {
            Some("EventHistory") => {
                if check(c).is_err() {
                    let h = args(left);
                    let name = form(
                        at(h, "event"),
                        at(h, "window").str().unwrap_or(""),
                        at(h, "measure").str().unwrap_or(""),
                    );
                    out.insert(name);
                }
                true
            }
            Some("ManaSpent") => {
                out.insert("mana spent");
                true
            }
            Some("CountManaSymbols") => {
                out.insert("other");
                true
            }
            _ => false,
        }
    }
    let mut set = std::collections::BTreeSet::new();
    walk(a, &mut set).then(|| set.into_iter().map(|n| shape(&format!("candidate {n}"))).collect())
}

/// What a refused kind `k` of ability `a` reports instead of itself: for
/// `ObjectFilter::Condition` the [`named`] forms, for `ObjectRef::Candidate`
/// nothing, when every `Condition` is about the candidate; else `None`.
pub(crate) fn refuse(a: &Value, k: &str) -> Option<Vec<String>> {
    match k {
        "ObjectFilter::Condition" => named(a),
        "ObjectRef::Candidate" => named(a).map(|_| Vec::new()),
        _ => None,
    }
}

/// An object filter `Condition` of a candidate event-history count.
fn condition(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("Condition") {
        return None;
    }
    let c = args(v);
    let inner = if kind(c) == Some("Not") { args(c) } else { c };
    // Any other condition is no history count: the shared lowering's refusal.
    if kind(at(args(inner), "left")) != Some("EventHistory") {
        return None;
    }
    Some(check(c).map(|(f, _)| f))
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

/// Counts in `v`: `[Condition, matched Condition, Candidate, ThisCombat,
/// matched ThisCombat]`.
fn tally(v: &Value, n: &mut [u32; 5]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    match kind(v) {
        Some("Condition") => {
            n[0] += 1;
            if let Ok((_, this_combat)) = check(args(v)) {
                n[1] += 1;
                n[4] += u32::from(this_combat);
            }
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

/// Whether kind `k` is exempted inside ability `a`: `ObjectFilter::Condition`
/// and `ObjectRef::Candidate` when every occurrence belongs to a lowered
/// candidate-history tree; `HistoryWindow::ThisCombat` only when every
/// `ThisCombat` window belongs to `AttackedControllerThisCombat`
/// (CR 508.7a, 508.6, 403.4, 120.2a, 120.3).
fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "ObjectFilter::Condition" | "ObjectRef::Candidate" | "HistoryWindow::ThisCombat"
    ) {
        return false;
    }
    let mut n = [0; 5];
    tally(a, &mut n);
    match k {
        "HistoryWindow::ThisCombat" => n[4] > 0 && n[3] == n[4] && n[0] == n[1] && n[2] == n[1],
        _ => n[0] > 0 && n[0] == n[1] && n[2] == n[1],
    }
}
