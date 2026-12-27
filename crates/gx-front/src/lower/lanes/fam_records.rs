//! `gx-front::lower::lanes::fam_records`: the counts of what happened this turn that name one
//! object of the count (CR 601.2i, 500.4).
//!
//! | Release | IR |
//! |---|---|
//! | `NthCast { by: One(AbilityController), ordinal: n, scope: Turn, spells: f }` | [`Filter::NthCast`]: the controller's nth spell of a kind in a turn |
//!
//! Another player's casts, a count over the game or an ordinal that is no constant of 1 or more
//! refuses by shape. The compile path reads the filter where a spell's cost is set
//! (`gx_compile::costred`) and refuses it by name at every other site.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &["CastScope::Turn", "ObjectFilter::NthCast"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    filter: Some(nth_cast),
    ..Hooks::NONE
};

/// One `NthCast` filter; `None` for every other kind.
fn nth_cast(v: &Value) -> Answer<Filter> {
    (kind(v) == Some("NthCast")).then(|| nth_of(args(v)))
}

fn nth_of(a: &Value) -> Result<Filter, Refusal> {
    let at = |k: &str| a.get(k).unwrap_or(&Value::Null);
    if at("scope").str() != Some("Turn") {
        return Err(shape("nth spell cast scope"));
    }
    if player_set(at("by"))? != PlayerSet::One(PlayerRef::You) {
        return Err(shape("nth spell cast of another player"));
    }
    let n = (kind(at("ordinal")) == Some("Constant"))
        .then(|| args(at("ordinal")).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("nth spell cast number"))?;
    Ok(Filter::NthCast(Box::new(filter(at("spells"))?), n))
}
