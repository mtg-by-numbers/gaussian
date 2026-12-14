//! Undaunted (CR 702.125a): the spell costs {1} less for each opponent its
//! caster has, and a player who has left the game is not one (702.125b).
//!
//! One printed ability lowers to one casting record that reduces by a generic
//! mana per living opponent (`Casting::ReducePerOpponent`); a second instance
//! is a second record and both apply (702.125c). The wrong compile
//! (`cr_keywords_4`) takes a flat {1} off whatever the table.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// The mechanic name this module lowers.
pub const NAME: &str = "Undaunted";

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when `name` is not undaunted.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != NAME {
        return None;
    }
    if !(null(x.get("amount")) && null(x.get("cost")) && null(x.get("filter"))) {
        return Some(Err(format!("engine:mechanic {NAME}")));
    }
    let one = vec![(None, 1)];
    let casting = if toggle::on("undaunted-flat") {
        Casting::ReduceSelf(one)
    } else {
        Casting::ReducePerOpponent(one)
    };
    Some(Ok(Ability::Casting(Box::new(casting))))
}
