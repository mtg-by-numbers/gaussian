//! `gx-front::lower::lanes::m1p_created`: the M1P-7 lane's lowering (CR 510.2,
//! 614.1a, 614.6, 615.1, 615.1a, 615.3). A resolving spell or ability's
//! `Operation::CreateReplacement` for the turn (`duration: EndOfTurn`,
//! `limit: UntilExpired`):
//!
//! - a `ZoneChange` from the battlefield to the graveyard whose body is one
//!   `ModifyEvent` `SetDestination` of exile: a `SameObject` filter lowers to
//!   [`Effect::DieExileThisTurn`], and any other lowered permanent filter
//!   lowers to [`Effect::DieExileMatching`];
//! - a `Damage` event (`grouping: SourceRecipient`, `subject: Recipient`,
//!   `kind: Combat | Any`) whose body is one `ModifyEvent` `PreventDamage`
//!   (`All`):
//!   - `recipients: Objects` (with `source_kind: Any`, `sources: Any`):
//!     `SameObject`, `InSet`, or a battlefield permanent filter lowers to
//!     [`Effect::PreventToObject`] (one per union arm for `InSet`);
//!   - `recipients: Players` (with `source_kind: Any | Permanent` and any
//!     lowered `sources` filter): lowers to [`Effect::PreventToPlayers`];
//!   - `recipients: ObjectsAndPlayers` (with `source_kind: Any`, `sources:
//!     Any`): lowers to [`Effect::PreventToPlayers`] followed by
//!     [`Effect::PreventToObject`] (via [`multi`]);
//! - an `Either` of two `Damage` arms over the same `SameObject(Target |
//!   Source)` ("dealt to and dealt by it") lowers via [`multi`] to
//!   [`Effect::PreventToObject`] followed by [`Effect::CreateShield`].
//!
//! Every other shape answers `None` and keeps today's refusal by the
//! operation's kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::shield::{CreatedShield, PreventToObject};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateReplacement",
    "ReplacementLimit::UntilExpired",
    "Operation::ModifyEvent",
    "ReplacementEvent::ZoneChange",
    "ReplacementEvent::Damage",
    "ReplacementEvent::Either",
    "EventChange::SetDestination",
    "EventChange::PreventDamage",
    "DamageRecipients::Objects",
    "DamageRecipients::Players",
    "DamageRecipients::ObjectsAndPlayers",
    "ObjectFilter::InSet",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// One `Operation` by its kind: a `CreateReplacement` of one of the supported
/// shapes, else `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateReplacement" || field(a, "duration").str() != Some("EndOfTurn") {
        return None;
    }
    let event = field(a, "event");
    match field(a, "limit").str() {
        Some("UntilExpired") => {
            if let Some(z) = event.get("ZoneChange") {
                return die_exile(z, a);
            }
            if let Some(d) = event.get("Damage") {
                return prevent(d, a);
            }
            None
        }
        Some("NextOccurrence") => event.get("Object").and_then(|o| leave_exile_next(o, a)),
        _ => None,
    }
}

/// A one-shot replacement for the rest of the turn: the next time that object
/// would leave the battlefield, exile it instead of putting it anywhere else
/// (CR 614.1, 614.5, 614.6).
fn leave_exile_next(o: &Value, a: &Value) -> Answer<Effect> {
    if field(o, "event").str() != Some("LeavesBattlefield")
        || change(a)?.get("SetDestination")?.str() != Some("Exile")
    {
        return None;
    }
    same_object(field(o, "objects")).map(|r| r.map(Effect::LeaveExileNext))
}

/// Whether `a` is a `CreateReplacement` of the next-leave-exile shape (checked
/// during census before `Result` rewriting and without field accounting).
fn is_leave_exile_next(a: &Value) -> bool {
    let Some(o) = field(a, "event").get("Object") else {
        return false;
    };
    let ins = field(a, "body")
        .get("instructions")
        .and_then(Value::arr)
        .unwrap_or(&[]);
    let [one] = ins else { return false };
    let op = field(args(one), "operation");
    field(a, "duration").str() == Some("EndOfTurn")
        && field(a, "limit").str() == Some("NextOccurrence")
        && field(o, "event").str() == Some("LeavesBattlefield")
        && kind(field(o, "objects")) == Some("SameObject")
        && kind(one) == Some("Effect")
        && kind(op) == Some("ModifyEvent")
        && field(args(op), "change")
            .get("SetDestination")
            .and_then(Value::str)
            == Some("Exile")
}

fn count_obj_events(ev: &Value) -> usize {
    if ev.get("Object").is_some() {
        1
    } else if let Some(xs) = ev.get("Either").and_then(Value::arr) {
        xs.iter().map(count_obj_events).sum()
    } else {
        0
    }
}

/// Exempts `ReplacedObjectEvent::LeavesBattlefield`, `ReplacementEvent::Object`,
/// and `ReplacementLimit::NextOccurrence` only inside an ability where every
/// occurrence sits in a matched `leave_exile_next` replacement (CR 614.1, 614.5).
fn exempt(a: &Value, k: &str) -> bool {
    let idx = match k {
        "ReplacedObjectEvent::LeavesBattlefield" => 0,
        "ReplacementEvent::Object" => 1,
        "ReplacementLimit::NextOccurrence" => 2,
        _ => return false,
    };
    let mut counts = [0usize; 4]; // [leaves_bf, obj_event, next_occ, matched]
    tally_leave_next(a, &mut counts);
    counts[3] > 0 && counts[idx] == counts[3]
}

fn tally_leave_next(v: &Value, n: &mut [usize; 4]) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| tally_leave_next(x, n)),
        Value::Obj(kv) => {
            if matches!(kind(v), Some("CreateReplacement" | "Replacement")) {
                n[1] += count_obj_events(field(args(v), "event"));
            }
            if kind(v) == Some("CreateReplacement") && is_leave_exile_next(args(v)) {
                n[3] += 1;
            }
            kv.iter().for_each(|(_, x)| tally_leave_next(x, n));
        }
        Value::Str(s) if s == "LeavesBattlefield" => n[0] += 1,
        Value::Str(s) if s == "NextOccurrence" => n[2] += 1,
        _ => {}
    }
}

/// The one `ModifyEvent` change the replacement's body makes, if it is
/// exactly one instruction.
fn change(a: &Value) -> Option<&Value> {
    let ins = field(a, "body")
        .get("instructions")
        .and_then(Value::arr)
        .unwrap_or(&[]);
    let [one] = ins else { return None };
    if kind(one) != Some("Effect") {
        return None;
    }
    let op = field(args(one), "operation");
    if kind(op) != Some("ModifyEvent") {
        return None;
    }
    if let Some(r) = args(one).get("result") {
        crate::fields::consume(
            r,
            "CR 614.1: single-instruction replacement body has no follower reading its result slot",
        );
    }
    Some(field(args(op), "change"))
}

/// The object a `SameObject` filter names, lowered as a reference (CR 400.7:
/// the engine keys the row to that incarnation); `None` for any other filter.
fn same_object(f: &Value) -> Option<Result<ObjSet, Refusal>> {
    (kind(f) == Some("SameObject")).then(|| filter::obj_ref(args(f)).map(ObjSet::One))
}

/// A replacement for the rest of the turn: it (or a matching permanent) is
/// exiled instead of dying (CR 614.1a, 614.6).
fn die_exile(z: &Value, a: &Value) -> Answer<Effect> {
    if field(z, "from").str() != Some("Battlefield")
        || field(z, "to").str() != Some("Graveyard")
        || change(a)?.get("SetDestination")?.str() != Some("Exile")
    {
        return None;
    }
    let objs = field(z, "objects");
    if let Some(one) = same_object(objs) {
        return Some(one.map(Effect::DieExileThisTurn));
    }
    Some(filter::filter(objs).map(|objects| Effect::DieExileMatching {
        // Wrong lowering (scenario mutant `DieExileMatchingDropsFilter`): drops
        // the dying-permanent filter to `Filter::Any`.
        objects: if crate::toggle::on("die-exile-matching-drops-filter") {
            Filter::Any
        } else {
            objects
        },
    }))
}

fn damage_plain(d: &Value) -> bool {
    field(d, "grouping").str() == Some("SourceRecipient")
        && field(d, "subject").str() == Some("Recipient")
}

fn combat_only(d: &Value) -> Option<bool> {
    match field(d, "kind").str() {
        // CR 510.2: combat damage only.
        Some("Combat") => Some(true),
        Some("Any") => Some(false),
        _ => None,
    }
}

fn any_sources(d: &Value) -> bool {
    field(d, "source_kind").str() == Some("Any") && kind(field(d, "sources")) == Some("Any")
}

/// Source filter of a `PreventToPlayers` event (`source_kind: Any | Permanent`;
/// `Spell` stays refused).
fn player_sources(d: &Value) -> Option<Result<Filter, Refusal>> {
    let sources = field(d, "sources");
    match field(d, "source_kind").str() {
        Some("Any") => Some(filter::filter(sources)),
        Some("Permanent") => Some(if kind(sources) == Some("Any") {
            Ok(Filter::Permanent)
        } else {
            filter::filter(sources)
        }),
        _ => None,
    }
}

/// Lowers an object-recipient filter (`SameObject`, `InSet`, or a battlefield
/// permanent filter) into one or more [`ObjSet`]s.
fn object_sets(f: &Value) -> Result<Vec<ObjSet>, Refusal> {
    if let Some(one) = same_object(f) {
        return one.map(|s| vec![s]);
    }
    if kind(f) == Some("InSet") {
        let mut sets = Vec::new();
        filter::set_list(args(f), &mut sets)?;
        return Ok(sets);
    }
    filter::filter(f).map(|filter| {
        vec![ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }]
    })
}

fn prevent_to_object(set: ObjSet, combat_only: bool) -> Effect {
    Effect::PreventToObject(Box::new(PreventToObject { set, combat_only }))
}

/// "Prevent all [combat] damage that would be dealt to [objects | players] this
/// turn" (CR 510.2, 615.1, 615.1a, 615.3).
fn prevent(d: &Value, a: &Value) -> Answer<Effect> {
    if !damage_plain(d) || !crate::lower::replace::prevents_all(change(a)?) {
        return None;
    }
    let combat_only = combat_only(d)?;
    let rec = field(d, "recipients");
    if let Some(players_v) = rec.get("Players") {
        let sources = player_sources(d)?;
        return Some(filter::player_set(players_v).and_then(|players| {
            sources.map(|sources| Effect::PreventToPlayers {
                players,
                // Wrong lowering (scenario mutant `PreventToPlayersDropsSource`):
                // drops the source filter to `Filter::Any`.
                sources: if crate::toggle::on("prevent-to-players-drops-source") {
                    Filter::Any
                } else {
                    sources
                },
                combat_only,
            })
        }));
    }
    let objs_v = rec.get("Objects")?;
    if !any_sources(d) {
        return None;
    }
    match object_sets(objs_v) {
        Ok(sets) if sets.len() == 1 => {
            Some(Ok(prevent_to_object(sets.into_iter().next().unwrap(), combat_only)))
        }
        Ok(_) => None,
        Err(e) => Some(Err(e)),
    }
}

/// Multi-effect `CreateReplacement` shapes expanded by `ability::unions`:
///
/// - `Either` of two `Damage` arms over the same `SameObject(Target | Source)`
///   ("prevent all [combat] damage that would be dealt to and dealt by it this
///   turn");
/// - `Damage` with `recipients: ObjectsAndPlayers` (with `source_kind: Any`,
///   `sources: Any`), lowered to `PreventToPlayers` followed by
///   `PreventToObject`;
/// - `Damage` with `recipients: Objects(InSet(...))` (e.g. spread multi-target
///   `Targets(0)`), lowered to one `PreventToObject` per set.
pub(crate) fn multi(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if let Some(r) = either(a) {
        return Some(r);
    }
    if field(a, "duration").str() != Some("EndOfTurn")
        || field(a, "limit").str() != Some("UntilExpired")
        || !crate::lower::replace::prevents_all(change(a)?)
    {
        return None;
    }
    let d = field(a, "event").get("Damage")?;
    if !damage_plain(d) || !any_sources(d) {
        return None;
    }
    let combat_only = combat_only(d)?;
    let rec = field(d, "recipients");
    if let Some(oap) = rec.get("ObjectsAndPlayers") {
        let players = filter::player_set(field(oap, "players"));
        let sets = object_sets(field(oap, "objects"));
        return Some(players.and_then(|players| {
            sets.map(|sets| {
                let mut out = vec![Effect::PreventToPlayers {
                    players,
                    sources: Filter::Any,
                    combat_only,
                }];
                // Wrong lowering (scenario mutant
                // `PreventObjectsAndPlayersDropsObjects`): drops the permanent
                // prevention half of `ObjectsAndPlayers`.
                if !crate::toggle::on("prevent-objects-and-players-drops-objects") {
                    out.extend(sets.into_iter().map(|s| prevent_to_object(s, combat_only)));
                }
                out
            })
        }));
    }
    let objs_v = rec.get("Objects")?;
    if kind(objs_v) != Some("InSet") {
        return None;
    }
    Some(
        object_sets(objs_v).map(|sets| {
            sets.into_iter()
                .map(|s| prevent_to_object(s, combat_only))
                .collect()
        }),
    )
}

/// "Prevent all [combat] damage that would be dealt to and dealt by [target
/// creature | this creature] this turn" (CR 615.1, 615.3, 510.2, 611.2c,
/// 400.7): an `Either` of two `Damage` arms over the same `SameObject(Target)`
/// or `SameObject(Source)` lowers to [`Effect::PreventToObject`] (to it) and
/// [`Effect::CreateShield`] (by it).
fn either(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if field(a, "duration").str() != Some("EndOfTurn")
        || field(a, "limit").str() != Some("UntilExpired")
        || !crate::lower::replace::prevents_all(change(a)?)
    {
        return None;
    }
    let [x, y] = field(a, "event").get("Either")?.arr()? else {
        return None;
    };
    let (x, y) = (x.get("Damage")?, y.get("Damage")?);
    let (to, by) = match (field(x, "recipients").str(), field(y, "recipients").str()) {
        (None, Some("Any")) => (x, y),
        (Some("Any"), None) => (y, x),
        _ => return None,
    };
    let combat_only = match field(to, "kind").str() {
        Some("Combat") => true,
        Some("Any") => false,
        _ => return None,
    };
    if !damage_plain(to)
        || !damage_plain(by)
        || field(to, "kind") != field(by, "kind")
        || field(to, "source_kind").str() != Some("Any")
        || kind(field(to, "sources")) != Some("Any")
        || !matches!(field(by, "source_kind").str(), Some("Permanent" | "Any"))
    {
        return None;
    }
    let obj_of = |f: &Value| (kind(f) == Some("SameObject")).then(|| filter::obj_ref(args(f)).ok()).flatten();
    let obj = obj_of(field(field(to, "recipients"), "Objects"))?;
    if !matches!(obj, ObjRef::Target(_) | ObjRef::Source) || obj_of(field(by, "sources")) != Some(obj) {
        return None;
    }
    Some(Ok(vec![
        Effect::PreventToObject(Box::new(PreventToObject {
            set: ObjSet::One(obj),
            combat_only,
        })),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::SameObject(obj),
            combat_only,
            gain_prevented: false,
        })),
    ]))
}
