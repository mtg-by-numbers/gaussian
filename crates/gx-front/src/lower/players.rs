//! `gx-front::lower::players`: the players lowering family: instructions done for each player, and the players they name (CR 608.2c, 101.4).
//!
//! A `ForEachPlayer` instruction lowers to [`Effect::ForEachPlayer`]: its
//! body, run once at each seat of its player set in turn order from the
//! active player (CR 101.4). The engine's loop takes two seat sets, so a
//! player set reduces to [`Seats::All`] or [`Seats::Opponents`]: `All`,
//! "each opponent" (`OpponentsOf` the controller), "each other player"
//! (`OthersThan` the controller, 102.3: every other seat in a free-for-all
//! game) and a `Union` or `Intersection` of those. Any other set refuses
//! `shape:player set <kind>`, so the count of each is the census's.
//!
//! A set cut down to the players with enough poison is an `Intersection`
//! of one of those sets with one `Matching { binding, condition }`
//! ([`matching`]): the loop over the set with its whole body under an
//! [`Effect::If`] of the condition, the binding the loop's player. The rules
//! find the players once, as the instruction is followed (CR 608.2c, 608.2h);
//! the loop asks at each seat. The two agree because the condition read is a
//! number of poison counters, which no pass changes for a later seat: a body of
//! anything but life, a draw, a mill or an exile to be played refuses. A loop
//! that names its first player (`starting_with`) or runs in a chosen
//! direction is refused: the engine starts at the active seat.
//!
//! The loop's player is a [`PlayerRef::Bound`] numbered by the loop's
//! `binding` (608.2c). A player the effect "affected" is refused
//! `shape:affected player`: its referent is not known here. The player a
//! trigger's event names, "that player" (603.2, 603.7c), is
//! [`PlayerRef::EventSubject`]; the compiler reads it from the resolving
//! ability's context and refuses it outside a trigger body, so the same node
//! lowers anywhere a `PlayerRef` is read.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md#set-registers); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Instruction::ForEachPlayer",
    "PlayerRef::Bound",
    "PlayerRef::EventSubject",
    "PlayerRef::EnchantedBy",
    "PlayerRef::PlayerOrControllerOf",
    "PlayerSet::OthersThan",
    "PlayerSet::Union",
    "PlayerSet::Intersection",
    "PlayerSet::Matching",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "players/8";

/// The effect a body instruction `i` of kind `ForEachPlayer` lowers to, or `None` for today's `Instruction::<kind>` refusal (`super::flow::instruction`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    (kind(i) == Some("ForEachPlayer")).then(|| for_each(args(i)))
}

/// The player a `PlayerRef` `p` that no other arm takes lowers to (a bound,
/// affected or event-subject player), or `None` for today's `PlayerRef::`
/// refusal (`super::filter::player_ref`).
pub fn player(p: &Value) -> Option<Result<PlayerRef, Refusal>> {
    match kind(p) {
        Some("Bound") => Some(binding(args(p)).map(PlayerRef::Bound)),
        Some("Affected") => Some(Err(shape("affected player"))),
        Some("EventSubject") => Some(Ok(PlayerRef::EventSubject)),
        // CR 115.4, 608.2h: "that player or that permanent's controller" for a
        // target slot; `gx-compile` emits `prop::PLAYER_OR_CONTROLLER` when the
        // target can name a player.
        Some("PlayerOrControllerOf") => Some(player_or_controller(args(p))),
        // CR 506.2, 508.5: the defending player of the source, read in the
        // body of the trigger of its own attack (whose stack object keeps
        // the seat once the source leaves combat); any other object or body
        // keeps its refusal.
        Some("DefendingPlayerOf")
            if kind(args(p)) == Some("Source") && super::evsubj::source_attacks() =>
        {
            Some(Ok(PlayerRef::DefendingPlayerOf(ObjRef::Source)))
        }
        // CR 506.2, 508.5: the attacker a single-attack trigger fired for.
        Some("DefendingPlayerOf")
            if kind(args(p)) == Some("EventSubject") && super::evsubj::attacker_event() =>
        {
            Some(Ok(PlayerRef::DefendingPlayerOf(ObjRef::EventSubject)))
        }
        // CR 303.4, 701.3a: "enchanted player", the player the source Aura is
        // attached to. Other objects than the source keep their refusal.
        Some("EnchantedBy") if kind(args(p)) == Some("Source") => {
            Some(Ok(PlayerRef::EnchantedBy(ObjRef::Source)))
        }
        _ => None,
    }
}

/// A loop's binding number.
fn binding(v: &Value) -> Result<u8, Refusal> {
    v.int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("for each binding"))
}

fn player_or_controller(v: &Value) -> Result<PlayerRef, Refusal> {
    match kind(v) {
        Some("Targets") => args(v)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| PlayerRef::ControllerOf(ObjRef::Target(s)))
            .ok_or_else(|| shape("player or controller of")),
        Some("Target") => {
            super::filter::target_index(args(v)).map(|s| PlayerRef::ControllerOf(ObjRef::Target(s)))
        }
        _ => Err(shape("player or controller of")),
    }
}

/// A `ForEachPlayer`'s arguments `a` (CR 608.2c, 101.4).
fn for_each(a: &Value) -> Result<Effect, Refusal> {
    // CR 613.1b, 108.3: every player gains control of the objects they own.
    if let Some(r) = super::owners::regain(a) {
        return r;
    }
    let set = a.get("players").unwrap_or(&Value::Null);
    let (seats, only) = match matching(set) {
        Some((outer, m)) => (seats(outer)?, Some(poisoned(m, a)?)),
        // CR 608.2c: "its controller", the players who controlled a moved object.
        None if kind(set) == Some("Matching") => (Seats::All, Some(moved_by(args(set), a)?)),
        None => (seats(set)?, None),
    };
    let moved = matches!(&only, Some(Cond::Compare(Num::Count(_), ..)));
    let null = |k: &str| a.get(k).is_none_or(Value::is_null);
    if !null("starting_with") {
        return Err(shape("for each starting player"));
    }
    if matches!(a.get("in_chosen_direction"), Some(Value::Bool(true))) {
        return Err(shape("for each direction"));
    }
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    let mut body = super::ability::body(a.get("body"), Vec::new())?.effects;
    if let Some(cond) = only {
        if !moved && !body.iter().all(keeps_poison) {
            return Err(shape("player set Matching"));
        }
        // The wrong lowering (`matching-players-ignored`) visits every one.
        if !crate::toggle::on("matching-players-ignored") {
            body = vec![Effect::If {
                cond,
                then: body,
                otherwise: Vec::new(),
            }];
        }
    }
    Ok(Effect::ForEachPlayer(Box::new(ForEach {
        binding: bound,
        seats,
        body,
    })))
}

/// The set and the `Matching` of an `Intersection` of one set with one
/// `Matching`, in either order; `None` for any other set.
fn matching(set: &Value) -> Option<(&Value, &Value)> {
    let is = |v: &Value| kind(v) == Some("Matching");
    match args(set).arr()? {
        [a, b] if kind(set) == Some("Intersection") && is(a) != is(b) => {
            Some(if is(a) { (b, args(a)) } else { (a, args(b)) })
        }
        _ => None,
    }
}

/// The condition of a `Matching` `m` of the loop `a`: the poison counters of the
/// loop's player compared with a constant (CR 122.1f); any other keeps the
/// refusal by kind.
fn poisoned(m: &Value, a: &Value) -> Result<Cond, Refusal> {
    let deny = || shape("player set Matching");
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    if binding(m.get("binding").unwrap_or(&Value::Null))? != bound {
        return Err(deny());
    }
    let c = m.get("condition").ok_or_else(deny)?;
    if kind(c) != Some("Compare") {
        return Err(deny());
    }
    match super::flow::condition(c).map_err(|_| deny())? {
        Cond::Compare(Num::Expr(x), by, Num::Fixed(n))
            if *x
                == Expr::PlayerCounters(
                    Counter::Poison,
                    PlayerSet::One(PlayerRef::Bound(bound)),
                ) =>
        {
            Ok(Cond::Compare(Num::Expr(x), by, Num::Fixed(n)))
        }
        _ => Err(deny()),
    }
}

/// The condition of a bare `Matching` `m` of the loop `a`: the loop's player
/// controlled one of the objects an earlier move made, as it last existed
/// (CR 608.2c, 608.2h): `Count(MovedBefore(i, Controller(Bound))) > 0`. The
/// body reads the same count, so the guard only skips a seat it would not act
/// for, and no pass in the body changes the moved set. Any other `Matching`
/// refuses by kind.
fn moved_by(m: &Value, a: &Value) -> Result<Cond, Refusal> {
    let deny = || shape("player set Matching");
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    if binding(m.get("binding").unwrap_or(&Value::Null))? != bound {
        return Err(deny());
    }
    let c = m.get("condition").ok_or_else(deny)?;
    match super::flow::condition(c).map_err(|_| deny())? {
        Cond::Compare(Num::Count(set), Cmp::Gt, Num::Fixed(0))
            if matches!(&*set, ObjSet::MovedBefore(_, f)
                if **f == Filter::Controller(Relation::Bound(bound))) =>
        {
            Ok(Cond::Compare(Num::Count(set), Cmp::Gt, Num::Fixed(0)))
        }
        _ => Err(deny()),
    }
}

/// Whether `e` leaves every player's poison counters as they are.
fn keeps_poison(e: &Effect) -> bool {
    match e {
        Effect::GainLife(..) | Effect::LoseLife(..) | Effect::Draw(..) | Effect::Mill(..) => true,
        Effect::Library(l) => matches!(**l, Library::ExileHeld { .. }),
        _ => false,
    }
}

/// A `PlayerSet` as the seats the engine's loop visits, or its refusal.
fn seats(v: &Value) -> Result<Seats, Refusal> {
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let each = |v: &Value| -> Result<Vec<Seats>, Refusal> {
        v.arr().unwrap_or(&[]).iter().map(seats).collect()
    };
    match kind(v) {
        Some("All") => Ok(Seats::All),
        Some("OpponentsOf" | "OthersThan") if you(args(v)) => Ok(Seats::Opponents),
        // A union is every seat any member has; an intersection only those every member has.
        Some("Union") => {
            let s = each(args(v))?;
            if s.is_empty() {
                return Err(shape("player set Union"));
            }
            Ok(if s.contains(&Seats::All) {
                Seats::All
            } else {
                Seats::Opponents
            })
        }
        Some("Intersection") => {
            let s = each(args(v))?;
            if s.is_empty() {
                return Err(shape("player set Intersection"));
            }
            Ok(if s.contains(&Seats::Opponents) {
                Seats::Opponents
            } else {
                Seats::All
            })
        }
        other => Err(shape(&format!("player set {}", other.unwrap_or("?")))),
    }
}
