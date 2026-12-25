//! `gx-front::lower::lanes::block_extra`: how many creatures a creature can block (CR 509.1a).
//!
//! `RuleChange::BlockCapacity` lowers to [`Change::BlockExtra`]: `Additional` of a constant is that
//! many creatures more than one, `Unlimited` is any number. A number that is counted ("for each
//! Equipment attached to it") refuses by shape.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::change::Change;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "RuleChange::BlockCapacity",
    "BlockCapacity::Additional",
    "BlockCapacity::Unlimited",
];

/// No hook: `lower::rule::change` calls [`capacity`] for its one rule change.
pub const HOOKS: Hooks = Hooks::NONE;

/// The change a `BlockCapacity` body `v` lowers to.
pub(in crate::lower) fn capacity(v: &Value) -> Result<Change, Refusal> {
    if v.str() == Some("Unlimited") {
        return Ok(Change::BlockExtra(u8::MAX));
    }
    let refuse = || shape("block capacity");
    let [(k, n)] = v.obj().ok_or_else(refuse)? else {
        return Err(refuse());
    };
    if k != "Additional" || kind(n) != Some("Constant") {
        return Err(refuse());
    }
    match args(n).int().map(u8::try_from) {
        Some(Ok(n @ 1..=254)) => Ok(Change::BlockExtra(n)),
        _ => Err(refuse()),
    }
}
