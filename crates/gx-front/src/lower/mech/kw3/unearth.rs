//! Unearth (CR 702.84a) as `Keyword::Unearth`: the mechanic's one mana
//! cost, with no `{X}`; any other cost refuses `engine:mechanic Unearth`.
//! `gx-compile::cycling::unearth` makes it the graveyard ability.

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, null};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Unearth"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Unearth").then(|| unearth(x))
}

/// CR 702.84a: "Unearth [cost]", a mana cost alone.
fn unearth(x: &Value) -> Result<Ability, Refusal> {
    let refused = || "engine:mechanic Unearth".to_owned();
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Ok(Ability::Keyword(Keyword::Unearth(*m))),
        _ => Err(refused()),
    }
}
