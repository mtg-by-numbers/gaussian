//! Encore (CR 702.141a) as `Keyword::Encore`: the mechanic's one mana cost, with
//! no `{X}`, filter or amount; any other shape (a cost with more than mana, encore
//! given to other cards) refuses `engine:mechanic Encore`.
//! `gx-compile::mech::encore` makes the keyword the graveyard ability.

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, null};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Encore"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Encore").then(|| {
        let refused = || "engine:mechanic Encore".to_owned();
        if !null(x.get("filter")) || !null(x.get("amount")) {
            return Err(refused());
        }
        let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
        match c.parts.as_slice() {
            [CostPart::Mana(m)] if m.x == 0 => Ok(Ability::Keyword(Keyword::Encore(*m))),
            _ => Err(refused()),
        }
    })
}
