//! Reconfigure (CR 702.151a): "Reconfigure [cost]" lowers to the keyword
//! [`Keyword::Reconfigure`] for a plain mana cost; its two abilities and the
//! loss of the creature type while attached are the compiler's
//! (`gx_compile::mech::reconfigure`). Any other cost refuses
//! `engine:mechanic Reconfigure`.

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Reconfigure"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(Ability::Keyword(Keyword::Reconfigure(m))),
        _ => Err(format!("engine:mechanic {name}")),
    })
}
