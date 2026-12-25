//! `gx-front::lower::lanes::m1_counters`: the CHUNK-m1counters lane's lowering. Seam stub
//! (SEAM-M1): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.
//!
//! This lane lowers named counters (CR 122.1): `{"Named":"StunCounter"}` is
//! `Counter::Stun` (CR 122.1d) and `{"Named":"PageCounter"}` is
//! `Counter::Page` (a counter with no rules meaning of its own), and every
//! name in `gx_ir::effect::PLAIN_COUNTERS` is a `Counter::Plain` (its kind is
//! exempt from the gate through [`HOOKS`]). Every other name keeps the shared
//! refusal `CounterName::<name>`, and `±1/±1` keeps the shared arm. It also lowers the two cost parts that move counters on the
//! source (CR 118.3, 602.2b, 122.6): `PutCounters` on the source becomes
//! [`CostPart::PutCountersOnSource`], and `RemoveCounters` from it keeps
//! [`Counter`] and an exact constant count.
//!
//! The counter-kind helper [`crate::lower::counter::kind`] is shared with the
//! enter family (`lower::enter`), so an entry counter or grant names the same
//! kinds.

use super::Hooks;
use crate::json::Value;
use crate::lower::counter::{kind as counter_kind, object_kind};
use crate::lower::{Refusal, args, filter, kind, null, shape};
use gx_ir::cost::CostPart;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
///
/// `CounterKind::Named` is here because this lane lowers two of its names and
/// refuses every other by `CounterName::<name>`; the two `CostPart`s are the
/// counter cost legs the shared cost lowering refuses.
pub const KINDS: &[&str] = &[
    "CounterKind::Named",
    "CounterName::StunCounter",
    "CounterName::ShieldCounter",
    "CounterName::FinalityCounter",
    "CounterName::PageCounter",
    "CounterName::GoldCounter",
    "CounterName::SoulCounter",
    "CounterName::IncubationCounter",
    "CounterName::FellowshipCounter",
    "CounterName::DivinityCounter",
    "CounterName::RevivalCounter",
    "CounterName::WishCounter",
    "CounterName::BaitCounter",
    "CounterName::StashCounter",
    "CounterName::TimeCounter",
    "CounterName::ChargeCounter",
    "CounterName::PoisonCounter",
    "CounterName::RadCounter",
    "CounterName::HoneCounter",
    "CostPart::PutCounters",
    "CostPart::RemoveCounters",
    "CounterAmount::Count",
    "KeywordAction::Proliferate",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    cost_part: Some(cost_part),
    exempt: Some(plain_name),
    ..Hooks::NONE
};

/// Whether kind `k` is the name of a counter with no rules meaning of its
/// own (CR 122.1; `gx_ir::effect::PLAIN_COUNTERS`) or a keyword counter (CR
/// 122.1b; `gx_ir::effect::KEYWORD_COUNTERS`), which
/// [`crate::lower::counter::kind`] lowers to `Counter::Plain` or
/// `Counter::Keyword` wherever a counter kind is read.
fn plain_name(_: &Value, k: &str) -> bool {
    k.strip_prefix("CounterName::").is_some_and(|n| {
        crate::lower::counter::plain(n)
            .or_else(|| crate::lower::counter::keyword(n))
            .is_some()
    })
}

/// A `PutCounters` operation whose one placement names a counter this lane
/// has an id for; `None` for every other operation and for `±1/±1`, which the
/// shared arm lowers.
fn effect(op: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if op != "PutCounters" {
        return None;
    }
    let Some([p]) = a.get("placements").and_then(Value::arr) else {
        return None;
    };
    let kind_v = p.get("kind").unwrap_or(&Value::Null);
    // A `Named` counter is this lane's to lower or refuse by its name;
    // `±1/±1` keeps the shared arm.
    kind_v.get("Named")?;
    let counter = match counter_kind(kind_v) {
        Ok(counter @ (Counter::Poison | Counter::Rad)) => {
            return Some((|| {
                if !null(p.get("selection")) {
                    return Err(shape("counter selection"));
                }
                let rec = p.get("recipients").unwrap_or(&Value::Null);
                if kind(rec) != Some("Players") {
                    return Err(match counter {
                        Counter::Poison => shape("poison counter on object"),
                        _ => shape("player counter on object"),
                    });
                }
                Ok(Effect::PutPlayerCounters {
                    players: filter::player_set(args(rec))?,
                    counter,
                    count: filter::number(p.get("amount").unwrap_or(&Value::Null))?,
                })
            })());
        }
        Ok(
            c @ (Counter::Stun
            | Counter::Page
            | Counter::Gold
            | Counter::Soul
            | Counter::Incubation
            | Counter::Fellowship
            | Counter::Divinity
            | Counter::Revival
            | Counter::Wish
            | Counter::Bait
            | Counter::Stash
            | Counter::Time
            | Counter::Charge
            | Counter::Loyalty
            | Counter::Defense
            | Counter::Shield
            | Counter::Finality
            | Counter::Hone
            | Counter::Plain(_)
            | Counter::Keyword(_)),
        ) => c,
        Ok(_) => return None,
        Err(e) => return Some(Err(e)),
    };
    Some((|| {
        if !null(p.get("selection")) {
            return Err(shape("counter selection"));
        }
        Ok(Effect::AddCounters {
            on: recipients(p.get("recipients").unwrap_or(&Value::Null))?,
            counter,
            count: filter::number(p.get("amount").unwrap_or(&Value::Null))?,
        })
    })())
}

/// A `PutCounters` or `RemoveCounters` cost part on the source (CR 118.3,
/// 602.2b, 122.6); `None` keeps today's `CostPart::<kind>` refusal.
fn cost_part(op: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    match op {
        "PutCounters" => put_on_source(a),
        "RemoveCounters" => remove_from_source(a),
        _ => None,
    }
}

/// One placement that puts a constant number of counters on the source.
fn put_on_source(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [p] = a.arr()? else {
        return None;
    };
    if !source_only(p.get("recipients").unwrap_or(&Value::Null)) || !null(p.get("selection")) {
        return None;
    }
    let Ok(kind) = object_kind(p.get("kind").unwrap_or(&Value::Null)) else {
        return None;
    };
    Some(
        constant(p.get("amount").unwrap_or(&Value::Null))
            .map(|count| CostPart::PutCountersOnSource { kind, count }),
    )
}

/// One removal from the source, of one known kind, with an exact constant
/// count.
fn remove_from_source(a: &Value) -> Option<Result<CostPart, Refusal>> {
    let [p] = a.get("removals").and_then(Value::arr)? else {
        return None;
    };
    if !controller_or_null(p.get("player")) {
        return None;
    }
    if !source_only(p.get("recipients").unwrap_or(&Value::Null)) {
        return remove_from_chosen(p);
    }
    if !null(p.get("selection")) {
        return None;
    }
    // `CounterAmount::Count(Count)`, a non-adjacent enum: the count is under
    // its variant name, and the release's exact count is `Exactly(Expr)`
    // (CR 122.1); `AtLeast` and any other count keep the shape refusal.
    let count = p.get("amount").and_then(|v| v.get("Count"))?;
    let count = match count.get("Exactly") {
        Some(c) => c,
        None if kind(count) == Some("Constant") => count,
        None => return Some(Err(shape("counter cost"))),
    };
    // No kind named is "a counter": counters of any kind (CR 122.8).
    let counter = match p.get("kind") {
        None | Some(Value::Null) => None,
        Some(k) => Some(object_kind(k).ok()?),
    };
    Some(constant(count).map(|count| CostPart::RemoveCounters {
        from: ObjRef::Source,
        counter,
        count: Num::Fixed(i32::from(count)),
    }))
}

/// One removal from a permanent its payer chooses (CR 118.3, 602.2b, 122.8):
/// `recipients` are the battlefield permanents passing a filter and
/// `selection` picks exactly one, by the ability's controller. The kind is one
/// counter kind, or none for "a counter".
fn remove_from_chosen(p: &Value) -> Option<Result<CostPart, Refusal>> {
    let recipients = p.get("recipients").unwrap_or(&Value::Null);
    let sel = p.get("selection").filter(|v| !v.is_null())?;
    if kind(recipients) != Some("Objects")
        || !controller_or_null(sel.get("player"))
        || sel
            .get("count")
            .and_then(|c| c.get("Exactly"))
            .is_none_or(|c| kind(c) != Some("Constant") || args(c).int() != Some(1))
    {
        return None;
    }
    let ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: f,
    } = filter::set(args(recipients)).ok()?
    else {
        return None;
    };
    let counter = match p.get("kind") {
        None | Some(Value::Null) => None,
        Some(k) => Some(object_kind(k).ok()?),
    };
    let count = p.get("amount").and_then(|v| v.get("Count"))?;
    let count = count.get("Exactly").unwrap_or(count);
    Some(constant(count).map(|count| CostPart::RemoveCountersFrom {
        filter: f,
        counter,
        count,
    }))
}

/// The removing player: absent, or the ability's controller (CR 122.1: the
/// source is on the battlefield under that player's control); any other player
/// refuses the cost part.
fn controller_or_null(p: Option<&Value>) -> bool {
    let Some(p) = p.filter(|p| !p.is_null()) else {
        return true;
    };
    match kind(p) {
        Some("AbilityController") => true,
        Some("One") => kind(args(p)) == Some("AbilityController"),
        _ => false,
    }
}

/// Whether a `Recipients` names exactly the source.
fn source_only(r: &Value) -> bool {
    kind(r) == Some("Objects")
        && kind(args(r)) == Some("One")
        && kind(args(args(r))) == Some("Source")
}

/// A `Constant` count of 1 to 255.
fn constant(v: &Value) -> Result<u8, Refusal> {
    if kind(v) != Some("Constant") {
        return Err(shape("counter cost"));
    }
    args(v)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n >= 1)
        .ok_or_else(|| shape("counter cost"))
}

/// A `Recipients` as an [`ObjSet`] (CR 115.1): the objects of a set, one
/// target index, or the index a `Target` names.
fn recipients(r: &Value) -> Result<ObjSet, Refusal> {
    match kind(r) {
        Some("Objects") => filter::set(args(r)),
        Some("Targets") => args(r)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| ObjSet::One(ObjRef::Target(s)))
            .ok_or_else(|| shape("recipients")),
        Some("Target") => filter::target_index(args(r)).map(|i| ObjSet::One(ObjRef::Target(i))),
        _ => Err(format!("Recipients::{}", kind(r).unwrap_or("?"))),
    }
}
