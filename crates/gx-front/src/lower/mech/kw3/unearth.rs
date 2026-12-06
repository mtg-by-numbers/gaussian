//! Unearth (CR 702.84a) as `Keyword::Unearth` and madness (CR 702.35a) as
//! `Keyword::Madness`: the mechanic's one mana cost, with no `{X}`; any other
//! cost refuses `engine:mechanic <name>`. `gx-compile::cycling::unearth`
//! makes unearth the graveyard ability; `gx-compile::cycling::madness` makes
//! madness the discard replacement and the cost its trigger casts for.

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, null};
use gx_ir::ability::Ability;
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 2] = ["Unearth", "Madness"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let k: fn(ManaCost) -> Keyword = match name {
        // CR 702.84a: "Unearth [cost]", a mana cost alone.
        "Unearth" => Keyword::Unearth,
        // CR 702.35a: "Madness [cost]", a mana cost alone.
        "Madness" => Keyword::Madness,
        _ => return None,
    };
    Some(mana_alone(name, x).map(|m| Ability::Keyword(k(m))))
}

/// The one mana cost of mechanic `name`, with no `{X}`, filter or amount.
fn mana_alone(name: &str, x: &Value) -> Result<ManaCost, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Ok(*m),
        _ => Err(refused()),
    }
}
