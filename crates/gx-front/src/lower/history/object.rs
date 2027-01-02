//! `gx-front::lower::history::object`: what one object did or had done to it this turn, as an
//! object filter: of each object a filter is tested on ([`candidate`], the data's `Candidate`), or
//! of the ability's source ([`source`]).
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
//! - Whether a candidate permanent has dealt damage at all, or combat damage, since it is the object
//!   it is (CR 400.7), lowers to [`Filter::HasDealtDamage`]: the `Damage` tree of "dealt damage this
//!   turn", of `kind` `Any` or `Combat`, in the window `ThisGame`.
//!
//! - Whether counters were put on the object this turn (CR 122.6), by "you", by an opponent or by
//!   anyone, of any kind or +1/+1 counters only, lowers to [`Filter::CountersPut`]: `Counters {
//!   by, change: Put, kind, objects: SameObject(..) }`, `ThisTurn`, `>= 1`, alone by its
//!   `Occurrences`, in a plain `Batch` by its `TotalAmount` too (no put is of 0 counters).
//!
//! Exactly these trees lower. A candidate tree that does not refuses under its form's name,
//! `shape:candidate <form>` ([`form`]); a condition that is not about the candidate refuses as the
//! bare kind. The source is asked about its counters alone: any other history of it is another
//! reader's, or refused there.

use super::super::dmgtrig::by_hit;
use super::super::filter::{player_set, relation_of};
use super::{at, history as event_history};
use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::players::dealt::at_least_one;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::cost::PowerTap;
use gx_ir::filter::{Arrival, CombatHistory, Filter, ObjRef, PlayerSet, Relation, Zone};

/// The keys of a `Damage` event.
const DAMAGE: [&str; 6] = [
    "grouping",
    "kind",
    "recipients",
    "source_kind",
    "sources",
    "subject",
];

/// Exact object key check: refuses unexpected schema fields rather than
/// ignoring them.
fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// Whether `v` is `SameObject(who)`, `who` an object the data names by its kind alone.
fn same(v: &Value, who: &str) -> bool {
    keys(v, &["kind", "args"])
        && kind(v) == Some("SameObject")
        && keys(args(v), &["kind"])
        && kind(args(v)) == Some(who)
}

/// Whether `v` is `SameObject(Candidate)` (CR 115.1).
fn same_candidate(v: &Value) -> bool {
    same(v, "Candidate")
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
    if !keys(d, &DAMAGE) {
        return Err(shape("history event"));
    }
    if !by_hit(d, false) {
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

/// "It has dealt damage" or "combat damage" (CR 120.2a, 510.2), to anything and in any turn: the
/// tree of [`dealt_by_candidate`] with no turn named.
fn damage_ever(d: &Value) -> Result<(Filter, bool), String> {
    let combat = match at(d, "kind").str() {
        Some("Any") => false,
        Some("Combat") => true,
        _ => return Err(shape("history event")),
    };
    let fits = keys(d, &DAMAGE)
        && by_hit(d, false)
        && at(d, "subject").str() == Some("Source")
        && at(d, "source_kind").str() == Some("Permanent")
        && same_candidate(at(d, "sources"))
        && at(d, "recipients").str() == Some("Any");
    if !fits {
        return Err(shape("history event"));
    }
    Ok((Filter::HasDealtDamage { combat }, false))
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
    } else if src_kind == Some("Permanent") && same(sources, "Source") {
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
    } else if keys(rec, &["Objects"]) && rec.get("Objects").is_some_and(|o| same(o, "EventSubject"))
    {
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
        (Filter::DealtDamageToPlayer { players, .. }, true) => Filter::DealtDamageToPlayer {
            players,
            combat: false,
        },
        (f, _) => f,
    };
    Ok((f, false))
}

/// `Counters { by, change: Put, kind, objects: SameObject(who) }`, alone or in a plain batch
/// (CR 122.6, 122.1).
fn counters_put(ev: &Value, who: &str) -> Result<Filter, Refusal> {
    let refuse = || shape("history event");
    let batch = ev.get("Batch");
    if batch.is_some_and(|b| {
        !keys(b, &["count", "event", "including", "per"])
            || !at(b, "count").is_null()
            || !at(b, "including").is_null()
            || at(b, "per").str() != Some("Subject")
    }) {
        return Err(refuse());
    }
    let c = at(batch.map_or(ev, |b| at(b, "event")), "Counters");
    let (by, of) = (at(c, "by"), at(c, "kind"));
    if !keys(c, &["by", "change", "kind", "objects"])
        || at(c, "change").str() != Some("Put")
        || !same(at(c, "objects"), who)
    {
        return Err(refuse());
    }
    let pt = at(of, "PowerToughness").arr().unwrap_or(&[]);
    let plus_one = match pt.iter().map(Value::int).collect::<Vec<_>>()[..] {
        [Some(1), Some(1)] if keys(of, &["PowerToughness"]) => true,
        _ if of.is_null() => false,
        _ => return Err(refuse()),
    };
    let by = if by.is_null() {
        None
    } else {
        match player_set(by).ok().and_then(relation_of) {
            Some(r @ (Relation::You | Relation::Opponent)) => Some(r),
            _ => return Err(refuse()),
        }
    };
    Ok(Filter::CountersPut { by, plus_one })
}

/// `Pair { event: Crews | Saddles, objects, others }` (CR 702.122c, 702.171c): the first was
/// tapped to crew or saddle the second. One of the two is the candidate, the other the ability's
/// source or, for what was crewed, the event's object.
fn crewed(p: &Value) -> Result<(Filter, bool), Refusal> {
    let (by, of) = (at(p, "objects"), at(p, "others"));
    let how = match at(p, "event").str() {
        Some("Crews") => PowerTap::Crew,
        Some("Saddles") => PowerTap::Saddle,
        _ => return Err(shape("history event")),
    };
    let f = match () {
        () if !keys(p, &["event", "objects", "others"]) => return Err(shape("history event")),
        () if same_candidate(by) && (same(of, "Source") || own_dealer(of)) => {
            Filter::Crewed(how, ObjRef::Source)
        }
        () if same_candidate(by) && same(of, "EventSubject") => {
            Filter::Crewed(how, ObjRef::EventSubject)
        }
        () if same(by, "Source") && same_candidate(of) => Filter::CrewedBy(how, ObjRef::Source),
        () => return Err(shape("history event")),
    };
    Ok((f, false))
}

/// Whether `v` is the same object as the dealer of the damage a trigger heard, and that is the
/// ability's own source (CR 603.2).
fn own_dealer(v: &Value) -> bool {
    kind(v) == Some("SameObject")
        && matches!(super::super::filter::obj_ref(args(v)), Ok(ObjRef::Source))
}

/// What the candidate did in combat (CR 508.1, 509.1g, 509.1h): "blocked", "was blocked", with one object or
/// any, and "attacked this combat". `None` for any other event `ev`.
fn combat_history(ev: &Value, this_combat: bool) -> Option<Result<CombatHistory, Refusal>> {
    let (one, pair) = (ev.get("Object"), ev.get("Pair"));
    let e = one.or(pair)?;
    let did = match at(e, "event").str()? {
        "Attacks" if this_combat && one.is_some() && keys(e, &["event", "objects"]) => {
            CombatHistory::ATTACKED
        }
        "Blocks" => CombatHistory::BLOCKED,
        "BecomesBlocked" if one.is_some() => CombatHistory::WAS_BLOCKED,
        "BecomesBlockedBy" if pair.is_some() => CombatHistory::WAS_BLOCKED,
        _ => return None,
    };
    let read = || {
        let refuse = || shape("combat history with");
        let (mine, theirs) = (at(e, "objects"), at(e, "others"));
        let (did, with) = if pair.is_none() {
            (keys(e, &["event", "objects"]) && same_candidate(mine)).then_some((did, None))
        } else if !keys(e, &["event", "objects", "others"]) {
            None
        } else if same_candidate(mine) {
            Some((did, Some(theirs)))
        } else if same_candidate(theirs) {
            // "This creature blocked it": the candidate is the other of the two.
            Some((
                did ^ (CombatHistory::BLOCKED | CombatHistory::WAS_BLOCKED),
                Some(mine),
            ))
        } else {
            None
        }
        .ok_or_else(refuse)?;
        let with = match with {
            None => None,
            Some(o) if kind(o) == Some("SameObject") => {
                Some(super::super::filter::obj_ref(args(o))?)
            }
            Some(_) => return Err(shape("combat history with a kind")),
        };
        Ok(CombatHistory {
            did,
            this_combat,
            with,
        })
    };
    Some(read())
}

/// `any` of these filters: what a creature did in combat, with the same one and in the same time, is one
/// question (CR 509.1g, 509.1h: "blocked or was blocked").
pub(in crate::lower) fn any_of(any: Vec<Filter>) -> Filter {
    let mut all = None;
    for f in &any {
        all = match (all, f) {
            (None, Filter::CombatHistory(x)) => Some(*x),
            (Some(a), Filter::CombatHistory(x))
                if (a.this_combat, a.with) == (x.this_combat, x.with) =>
            {
                Some(CombatHistory {
                    did: a.did | x.did,
                    ..a
                })
            }
            _ => return Filter::AnyOf(any),
        };
    }
    // Wrong lowering (CR 509.1h): only the first of them is asked.
    if crate::toggle::on("blocked-or-was-blocked-reads-one") {
        return any.into_iter().next().unwrap_or(Filter::Any);
    }
    all.map_or(Filter::AnyOf(any), Filter::CombatHistory)
}

/// Whether the history `h` counts counters put on objects.
fn counts_puts(h: &Value) -> bool {
    let ev = at(h, "event");
    ev.get("Counters").is_some() || at(at(ev, "Batch"), "event").get("Counters").is_some()
}

/// [`counters_put`] of the whole history `h`: this turn's, measured as it can be.
fn put_this_turn(h: &Value, who: &str) -> Result<Filter, Refusal> {
    let batch = at(h, "event").get("Batch").is_some();
    match at(h, "measure").str() {
        Some("Occurrences") => {}
        Some("TotalAmount") if batch => {}
        _ => return Err(shape("history measure")),
    }
    if at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("history window"));
    }
    counters_put(at(h, "event"), who)
}

/// The counters put this turn on the ability's source, a history `left` tested by `t`; `None` for
/// any other history.
pub(super) fn source(left: &Value, t: &Value) -> Answer<Filter> {
    let h = event_history(left).filter(|h| counts_puts(h))?;
    let on = |o: &Value| same(o, "Source");
    let ev = at(h, "event");
    let c = at(ev.get("Batch").map_or(ev, |b| at(b, "event")), "Counters");
    on(at(c, "objects"))
        .then(|| put_this_turn(h, "Source").and_then(|f| at_least_one(t).map(|()| f)))
}

/// The filter the whole tree of `Condition`'s argument `c` says.
fn check(c: &Value) -> Result<Filter, Refusal> {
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
    if counts_puts(h) {
        let f = put_this_turn(h, "Candidate")?;
        at_least_one(at(args(inner), "test"))?;
        return Ok(if neg { Filter::Not(Box::new(f)) } else { f });
    }
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("history measure"));
    }
    let ev = at(h, "event");
    let one = |k: &str| ev.get(k).filter(|_| keys(ev, &[k]));
    let (base, flip) = match at(h, "window").str() {
        window @ Some("ThisTurn" | "ThisCombat")
            if let Some(f) = combat_history(ev, window == Some("ThisCombat")) =>
        {
            (Filter::CombatHistory(f?), false)
        }
        Some("ThisCombat") if !neg => {
            attack(ev)?;
            (Filter::AttackedControllerThisCombat, false)
        }
        Some("ThisTurn") => match (one("ZoneChange"), one("Damage"), one("Object")) {
            (Some(z), ..) => entered_this_turn(z)?,
            (_, Some(d), _) => damage_this_turn(d)?,
            (.., Some(o)) => attacked_this_turn(o)?,
            _ => crewed(one("Pair").ok_or_else(|| shape("history event"))?)?,
        },
        Some("ThisGame") => damage_ever(one("Damage").ok_or_else(|| shape("history event"))?)?,
        _ => return Err(shape("history window")),
    };
    at_least_one(at(args(inner), "test"))?;
    Ok(if neg ^ flip {
        Filter::Not(Box::new(base))
    } else {
        base
    })
}

/// Whether `v` holds `ObjectRef::Candidate` anywhere.
fn has_candidate(v: &Value) -> bool {
    kind(v) == Some("Candidate")
        || v.arr().is_some_and(|a| a.iter().any(has_candidate))
        || v.obj()
            .is_some_and(|m| m.iter().any(|(_, x)| has_candidate(x)))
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
            () if matches!(
                at(body, "kind").str(),
                Some("Noncombat" | "Excess" | "Combat")
            ) =>
            {
                "damage kind"
            }
            () => "damage pair",
        };
    }
    match (key, sub, window) {
        ("Pair", "Blocks" | "BecomesBlockedBy", "ThisTurn")
        | ("Object", "BecomesBlocked", "ThisTurn") => "block pair this turn",
        ("Pair", "BecomesBlockedBy", "ThisCombat") => "blocked by this combat",
        ("Pair", "Crews" | "Saddles", _) => "crewed or saddled",
        ("Object", "Attacks" | "Blocks", "ThisCombat") => "attacked or blocked this combat",
        ("Spell", "Cast", _) => "cast this turn",
        ("Counters", _, _) => "counters this turn",
        ("Batch", _, _) if at(body, "event").get("Counters").is_some() => "counters this turn",
        _ => "other",
    }
}

/// The object filter `Condition` whose condition is `c`: a history of the candidate (CR 115.1).
pub(in crate::lower) fn candidate(c: &Value) -> Result<Filter, Refusal> {
    let inner = if kind(c) == Some("Not") { args(c) } else { c };
    let left = at(args(inner), "left");
    if kind(inner) != Some("Compare") || !has_candidate(c) {
        return Err("ObjectFilter::Condition".into());
    }
    let named = match kind(left) {
        Some("EventHistory") => match check(c) {
            Ok(f) => return Ok(f),
            Err(_) => {
                let h = args(left);
                let word = |k| at(h, k).str().unwrap_or("");
                form(at(h, "event"), word("window"), word("measure"))
            }
        },
        Some("ManaSpent") => match super::super::arith::was_mana_spent(args(inner)) {
            Some(f) if kind(c) == Some("Not") => return Ok(Filter::Not(Box::new(f))),
            Some(f) => return Ok(f),
            None => "mana spent",
        },
        Some("CountManaSymbols") => "other",
        _ => return Err("ObjectFilter::Condition".into()),
    };
    Err(shape(&format!("candidate {named}")))
}

/// An `ObjectFilter::History` atom `v` ("was activated this turn", CR 700.10; "was put into a
/// graveyard this turn / this combat", CR 404.1, 506.1; "enlisted a creature this combat",
/// CR 702.154c; "convoked it", CR 702.51c; "attacked during its controller's / your last turn",
/// CR 508.1), or an `ObjectFilter::ArrivedThisTurn` atom ([`arrived`]).
pub(in crate::lower) fn history(v: &Value) -> Option<Filter> {
    let a = args(v);
    if kind(v) == Some("ArrivedThisTurn") {
        return arrived(a);
    }
    if !keys(a, &["event", "window"]) {
        return None;
    }
    let ev = a.get("event")?;
    if ev.str() == Some("Attacked")
        && let Some(whose) = a.get("window").and_then(|w| w.get("LastTurnOf"))
    {
        return last_attack(whose);
    }
    match a.get("window").and_then(Value::str)? {
        "ThisTurn" => history_this_turn(ev),
        "ThisCombat" => history_this_combat(ev),
        "ThisGame" => history_this_game(ev),
        _ => None,
    }
}

/// `ObjectFilter::History` in the window `ThisTurn`.
fn history_this_turn(ev: &Value) -> Option<Filter> {
    match ev.str() {
        Some("AbilityActivated") => return Some(Filter::ActivatedThisTurn),
        Some("DiedOrPutFromBattlefield") => {
            return Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield)));
        }
        Some("PutIntoGraveyard") => return Some(Filter::ArrivedThisTurn(Arrival::Anywhere)),
        Some("Milled") => return Some(Filter::ArrivedThisTurn(Arrival::Milled)),
        // CR 702.29a: a card is cycled by discarding it.
        Some("Discarded" | "CycledOrDiscarded") => {
            return Some(Filter::ArrivedThisTurn(Arrival::Discarded));
        }
        _ => {}
    }
    // CR 120.3, 603.10a: dealt damage by this object.
    if keys(ev, &["DamagedBy"])
        && ev
            .get("DamagedBy")
            .is_some_and(|by| kind(by) == Some("Source"))
    {
        return Some(Filter::WasDealtDamageBy(ObjRef::Source));
    }
    None
}

/// `ObjectFilter::History` in the window `ThisCombat`: enlisted a creature (CR 702.154c) or put
/// into a graveyard this combat (CR 404.1, 506.1).
fn history_this_combat(ev: &Value) -> Option<Filter> {
    let did = match ev.str() {
        Some("PutIntoGraveyard") => CombatHistory::PUT_IN_YARD,
        None if enlisted_creature(ev) => CombatHistory::ENLISTED,
        _ => return None,
    };
    Some(Filter::CombatHistory(CombatHistory {
        did,
        this_combat: true,
        with: None,
    }))
}

/// Whether `ev` is `{ Enlisted: CardType("Creature") }` with no extra fields (CR 702.154c).
fn enlisted_creature(ev: &Value) -> bool {
    keys(ev, &["Enlisted"])
        && ev.get("Enlisted").is_some_and(|c| {
            keys(c, &["kind", "args"])
                && kind(c) == Some("CardType")
                && args(c).str() == Some("Creature")
        })
}

/// `ObjectFilter::History` in the window `ThisGame`: convoked this spell (CR 702.51c).
fn history_this_game(ev: &Value) -> Option<Filter> {
    if !keys(ev, &["Convoked"]) {
        return None;
    }
    let who = ev.get("Convoked")?;
    let is_src = match kind(who) {
        Some("Source") => true,
        Some("EventSubject") => super::super::evsubj::self_enter(),
        _ => false,
    };
    is_src.then_some(Filter::ConvokedSource)
}

/// "It attacked during its controller's last turn", or during yours (CR 508.1).
fn last_attack(whose: &Value) -> Option<Filter> {
    let yours = match kind(whose)? {
        "AbilityController" => true,
        "ControllerOf" if kind(args(whose)) == Some("Candidate") => false,
        _ => return None,
    };
    Some(Filter::AttackedLastTurn { yours })
}

/// "Put into a graveyard from the battlefield / from a library / from anywhere
/// this turn" (CR 400.7, 404.1, 500.4): any other `from` is `None`, the
/// arrival code (`gx_state::facts::arrived`) folding the other zones together.
fn arrived(a: &Value) -> Option<Filter> {
    let from = a.get("from")?;
    match from.str() {
        _ if from.is_null() => Some(Filter::ArrivedThisTurn(Arrival::Anywhere)),
        Some("Battlefield") => Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield))),
        Some("Library") => Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Library))),
        _ => None,
    }
}
