//! `gx-front::lower::players`: the players lowering family: instructions done for each player, and the players they name (CR 608.2c, 101.4).
//!
//! A `ForEachPlayer` instruction lowers to [`Effect::ForEachPlayer`]: its
//! body, run once at each seat of its player set in turn order from the
//! active player (CR 101.4). The engine's loop takes two seat sets, so a
//! player set reduces to [`Seats::All`] or [`Seats::Opponents`]: `All`,
//! "each opponent" (`OpponentsOf` the controller), "each other player"
//! (`OthersThan` the controller, 102.3: every other seat in a free-for-all
//! game) and a `Union` or `Intersection` of those. Any other set refuses
//! `shape:player set <kind>`, so the count of each is the census's. A loop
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
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Instruction::ForEachPlayer",
    "PlayerRef::Bound",
    "PlayerRef::EventSubject",
    "PlayerSet::OthersThan",
    "PlayerSet::Union",
    "PlayerSet::Intersection",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "players/3";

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
        _ => None,
    }
}

/// A loop's binding number.
fn binding(v: &Value) -> Result<u8, Refusal> {
    v.int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("for each binding"))
}

/// A `ForEachPlayer`'s arguments `a` (CR 608.2c, 101.4).
fn for_each(a: &Value) -> Result<Effect, Refusal> {
    let set = a.get("players").unwrap_or(&Value::Null);
    let seats = seats(set)?;
    let null = |k: &str| a.get(k).is_none_or(Value::is_null);
    if !null("starting_with") {
        return Err(shape("for each starting player"));
    }
    if matches!(a.get("in_chosen_direction"), Some(Value::Bool(true))) {
        return Err(shape("for each direction"));
    }
    let bound = binding(a.get("binding").unwrap_or(&Value::Null))?;
    let body = super::ability::body(a.get("body"), Vec::new())?.effects;
    Ok(Effect::ForEachPlayer(Box::new(ForEach {
        binding: bound,
        seats,
        body,
    })))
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
