//! Foretell (CR 702.143a) as `Keyword::Foretell(cost)`: one mana cost with
//! no `{X}`. Any other form (a non-mana foretell cost, a filter or an
//! amount) refuses `engine:mechanic Foretell`. `gx-compile::mech` records it
//! for the engine's special action (`gx-core::control::special::foretell`,
//! CR 116.2h) and the cast of the foretold card
//! (`gx-core::control::cast::origin::foretell`).

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::null;
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;

/// CR 702.143a: "Foretell [cost]", the cost a mana cost.
pub(super) fn lower(x: &Value) -> Option<Ability> {
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return None;
    }
    let c = cost(x.get("cost").unwrap_or(&Value::Null)).ok()?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Some(Ability::Keyword(Keyword::Foretell(*m))),
        _ => None,
    }
}
