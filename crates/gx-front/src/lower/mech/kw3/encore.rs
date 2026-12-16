//! Encore (CR 702.141a) as `Keyword::Encore` (fixed mana cost) or
//! `Keyword::EncoreOwnCost` (`CostPart::ManaCostOf(Source)`, CR 202.1a, 118.6):
//! no `{X}`, filter or amount; any other shape refuses `engine:mechanic Encore`.
//! `gx-compile::mech::encore` makes the keyword the graveyard ability or
//! compiles a static granting `EncoreOwnCost` to graveyard cards.

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{Refusal, kind, null};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Encore"];

/// Whether `c` is `{"parts": [{"ManaCostOf": {"kind": "Source"}}]}` (CR 202.1a).
fn own_mana_cost(c: &Value) -> bool {
    let Some([part]) = c.get("parts").and_then(Value::arr) else {
        return false;
    };
    matches!(
        part.obj(),
        Some([(k, v)]) if k == "ManaCostOf" && kind(v) == Some("Source")
    )
}

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Encore").then(|| {
        let refused = || "engine:mechanic Encore".to_owned();
        if !null(x.get("filter")) || !null(x.get("amount")) {
            return Err(refused());
        }
        let raw = x.get("cost").unwrap_or(&Value::Null);
        if own_mana_cost(raw) {
            return Ok(Ability::Keyword(Keyword::EncoreOwnCost));
        }
        let c = cost(raw)?;
        match c.parts.as_slice() {
            [CostPart::Mana(m)] if m.x == 0 => Ok(Ability::Keyword(Keyword::Encore(*m))),
            _ => Err(refused()),
        }
    })
}
