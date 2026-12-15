//! Bestow (CR 702.103a) as `Keyword::Bestow`: the mechanic's one mana cost
//! (`Bestow` with no `{X}`, `BestowX` with `{X}`); any other cost refuses
//! `engine:mechanic Bestow` (or `BestowX`). A normal creature card with it
//! takes [`Layout::Bestow`] ([`layout`]), whose face 1 the program builds as
//! the bestowed Aura (`gx_compile::bestow`).

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::card::{Card, Layout};
use gx_ir::cost::CostPart;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 2] = ["Bestow", "BestowX"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    matches!(name, "Bestow" | "BestowX").then(|| bestow(name, x))
}

/// CR 702.103a: "Bestow [cost]", a mana cost alone (`Bestow` with no `{X}`,
/// `BestowX` with one or more `{X}`).
fn bestow(name: &str, x: &Value) -> Result<Ability, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
    let wants_x = name == "BestowX";
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if (m.x > 0) == wants_x => Ok(Ability::Keyword(Keyword::Bestow(*m))),
        _ => Err(refused()),
    }
}

/// The layout of a normal-frame face: [`Layout::Bestow`] for a creature card
/// with bestow (CR 702.103a, 702.103b), else [`Layout::Normal`]. The wrong
/// compile (toggle `bestow-lowers-as-normal`) keeps the normal layout, so the
/// card has no bestowed face to cast.
pub fn layout(card: &Card) -> Layout {
    let has = card
        .abilities
        .iter()
        .any(|a| matches!(a, Ability::Keyword(Keyword::Bestow(_))));
    if has && card.is(CardType::Creature) && !toggle::on("bestow-lowers-as-normal") {
        Layout::Bestow
    } else {
        Layout::Normal
    }
}
