//! `lower::statics::yard`: a static ability that says it works from its
//! owner's graveyard (CR 113.6b, 604.2): while the card is in its owner's
//! graveyard and they control a matching object, some objects have a keyword.
//!
//! The `Scoped` node's own condition is the static's condition (CR 611.3a):
//! it lowers onto the inner static's [`StaticCond`] through the same reading a
//! `Conditional` static gets, so the engine needs no second kind of
//! condition. Only a static over a set of battlefield objects lowers; the
//! scope of "this" or "attached" and a static that carries a condition of its
//! own refuse `shape:scoped graveyard static`.

use super::super::{Refusal, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::statics::Scope;

/// The `Scoped` node `x` of the graveyard around the `Static` `inner`.
pub(in crate::lower) fn scoped(x: &Value, inner: &Value) -> Result<Ability, Refusal> {
    let refuse = || shape("scoped graveyard static");
    let Ability::Static(mut s) = super::super::ability::ability(inner)? else {
        return Err(refuse());
    };
    if s.cond.is_some() || !matches!(s.scope, Scope::Objects(_)) {
        return Err(refuse());
    }
    if let Some(c) = x.get("condition").filter(|c| !null(Some(c))) {
        s.cond = Some(super::cond(c, &s)?);
    }
    Ok(Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        reinforce: false,
        ability: Ability::Static(s),
    })))
}
