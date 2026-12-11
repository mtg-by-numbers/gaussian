//! `Change::GrantAbility` (CR 613.1f, 113.10): a static that gives its
//! objects an activated or a triggered ability, `"<objects> have '<ability>'"`.
//!
//! The granted ability lowers as any ability of its kind does; the grantee is
//! its source (CR 113.10b), so `Source` in its body names the grantee. Any
//! other payload (a keyword-like mechanic, a casting permission, a static)
//! keeps its refusal by the change's name. `gx-compile` serves a static grant of
//! a triggered ability; any other grant refuses there (`engine:granted ability kind`).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;

/// Whether `a` (unwrapping `WithPresentation`) is an `Annihilator` mechanic node.
fn is_annihilator(mut a: &Value) -> bool {
    while kind(a) == Some("WithPresentation") {
        let Some(inner) = args(a).get("ability") else {
            return false;
        };
        a = inner;
    }
    kind(a) == Some("Mechanic")
        && args(a).get("mechanic").and_then(Value::str) == Some("Annihilator")
}

/// The change a `GrantAbility` node's payload `a` lowers to.
pub(super) fn change(a: &Value) -> Result<Change, Refusal> {
    match kind(a) {
        Some("Activated" | "Triggered") => {
            super::ability::ability(a).map(|x: Ability| Change::GrantAbility(Box::new(x)))
        }
        // CR 702.86a, 113.10, 613.1f: granted Annihilator N lowers as a granted
        // ability so each instance compiles to a layer-6 GrantTrigger row.
        Some("Mechanic" | "WithPresentation") if is_annihilator(a) => match super::mech::ability(a)
        {
            Some(Ok(ab @ Ability::Keyword(Keyword::Annihilator(_)))) => {
                Ok(Change::GrantAbility(Box::new(ab)))
            }
            Some(Err(r)) => Err(r),
            _ => Err("Change::GrantAbility".to_owned()),
        },
        _ => Err("Change::GrantAbility".to_owned()),
    }
}
