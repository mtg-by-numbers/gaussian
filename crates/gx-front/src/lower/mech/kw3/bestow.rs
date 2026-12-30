//! Mutate (CR 702.140a) as `Keyword::Mutate`, its one mana cost, whose card takes
//! [`Layout::Mutate`], and bestow (CR 702.103a) as `Keyword::Bestow`: the mechanic's one mana cost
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
pub const MECHANICS: &[&str] = &["Bestow", "BestowX", "Mutate"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    MECHANICS.contains(&name).then(|| bestow(name, x))
}

/// CR 702.103a: "Bestow [cost]", a mana cost alone (`Bestow` with no `{X}`,
/// `BestowX` with one or more `{X}`), or the mutate cost (CR 702.140a).
fn bestow(name: &str, x: &Value) -> Result<Ability, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null))?;
    let wants_x = name == "BestowX";
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if name == "Mutate" && m.x == 0 => {
            Ok(Ability::Keyword(Keyword::Mutate(*m)))
        }
        [CostPart::Mana(m)] if name != "Mutate" && (m.x > 0) == wants_x => {
            Ok(Ability::Keyword(Keyword::Bestow(*m)))
        }
        _ => Err(refused()),
    }
}

/// The layout of a normal-frame face: [`Layout::Mutate`] for a creature card with
/// mutate (CR 702.140a), [`Layout::Bestow`] for a creature card
/// with bestow (CR 702.103a, 702.103b), else [`Layout::Normal`]. The wrong
/// compile (toggle `bestow-lowers-as-normal`) keeps the normal layout, so the
/// card has no bestowed face to cast.
pub fn layout(card: &Card) -> Layout {
    let any = |f: fn(&Ability) -> bool| card.abilities.iter().any(f);
    let has = any(|a| matches!(a, Ability::Keyword(Keyword::Bestow(_))));
    if any(|a| matches!(a, Ability::Keyword(Keyword::Mutate(_)))) && card.is(CardType::Creature) {
        Layout::Mutate
    } else if has && card.is(CardType::Creature) && !toggle::on("bestow-lowers-as-normal") {
        Layout::Bestow
    } else {
        Layout::Normal
    }
}
