//! `gx-front::lower::discard`: the discard lowering family: a player discarding cards from their hand (CR 701.9).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Discard { amount, players, random: false }` | `Discard::Cards` (the amount is a number the lowering already reads: a constant, X, a count) |
//!
//! "Discard your hand" is the grammar's count of the cards in that hand, so it
//! lowers as a count that reaches every card and the engine poses no choice.
//!
//! Refused by name: a discard at random (`shape:discard random`: the engine
//! draws from the chance source at an op that has no source in its
//! hook, `exec.rs` `discard_step`'s call), and any `players` or `amount` the
//! shared lowering refuses. The cost form ("discard a card" paid) is
//! `CostPart::Discard`, not an operation, and keeps its path.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, player_set};
use super::{Refusal, shape};
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Operation::Discard"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "discard/1";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (kind == "Discard").then(|| cards(a).map(|d| Effect::Discard(Box::new(d))))
}

/// A `Discard` operation (CR 701.9a): each player of a set discards a number of cards.
fn cards(a: &Value) -> Result<Discard, Refusal> {
    match a.get("random") {
        None | Some(Value::Null | Value::Bool(false)) => {}
        Some(_) => return Err(shape("discard random")),
    }
    Ok(Discard::Cards {
        players: player_set(field(a, "players"))?,
        count: number(field(a, "amount"))?,
        random: false,
    })
}

/// The event an `EventSpec::Discard` `ev` lowers to, or `None` for today's `EventSpec::<kind>` refusal (`super::ability::trigger_event`).
pub fn event(ev: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let _ = ev;
    None
}
