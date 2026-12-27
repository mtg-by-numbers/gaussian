//! Unearth (CR 702.84a) as `Keyword::Unearth` and madness (CR 702.35a) as
//! `Keyword::Madness`: the mechanic's one mana cost, with no `{X}`; any other
//! cost refuses `engine:mechanic <name>`. `gx-compile::cycling::unearth`
//! makes unearth the graveyard ability; `gx-compile::cycling::madness` makes
//! madness the discard replacement and the cost its trigger casts for.
//! Miracle (CR 702.94a) is `Keyword::Miracle` with its mana cost, `{X}` allowed.
//! Rebound (CR 702.88a) has no cost: a plain `Rebound` node lowers to
//! `Keyword::Rebound`, one with a cost, filter or amount refuses
//! `engine:mechanic Rebound`; `gx-compile::mech` keeps it on an instant or
//! sorcery face only.

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, null};
use gx_ir::ability::Ability;
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Unearth", "Madness", "Miracle", "Rebound"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let k: fn(ManaCost) -> Keyword = match name {
        // CR 702.84a: "Unearth [cost]", a mana cost alone.
        "Unearth" => Keyword::Unearth,
        // CR 702.35a: "Madness [cost]", a mana cost alone.
        "Madness" => Keyword::Madness,
        // CR 702.94a: "Miracle [cost]", a mana cost alone, which may have {X} (CR 107.3a).
        "Miracle" => Keyword::Miracle,
        // CR 702.88a: "Rebound", no cost.
        "Rebound" => return Some(plain(name, x).map(|()| Ability::Keyword(Keyword::Rebound))),
        _ => return None,
    };
    Some(mana_alone(name, x).map(|m| Ability::Keyword(k(m))))
}

/// The one mana cost of mechanic `name`, with no filter or amount, and `{X}` only for miracle.
fn mana_alone(name: &str, x: &Value) -> Result<ManaCost, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 || name == "Miracle" => Ok(*m),
        _ => Err(refused()),
    }
}

/// A mechanic `name` with no cost, filter or amount.
fn plain(name: &str, x: &Value) -> Result<(), Refusal> {
    let bare = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    if bare {
        Ok(())
    } else {
        Err(format!("engine:mechanic {name}"))
    }
}
