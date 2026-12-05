//! `Change::GrantAbility` (CR 613.1f, 113.10): a static that gives its
//! objects an activated or a triggered ability, `"<objects> have '<ability>'"`.
//!
//! The granted ability lowers as any ability of its kind does; the grantee is
//! its source (CR 113.10b), so `Source` in its body names the grantee. Any
//! other payload (a keyword-like mechanic, a casting permission, a static)
//! keeps its refusal by the change's name. `gx-compile` serves a static grant of
//! a triggered ability; any other grant refuses there (`engine:granted ability kind`).

use super::{Refusal, kind};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;

/// The change a `GrantAbility` node's payload `a` lowers to.
pub(super) fn change(a: &Value) -> Result<Change, Refusal> {
    match kind(a) {
        Some("Activated" | "Triggered") => {
            super::ability::ability(a).map(|x: Ability| Change::GrantAbility(Box::new(x)))
        }
        _ => Err("Change::GrantAbility".to_owned()),
    }
}
