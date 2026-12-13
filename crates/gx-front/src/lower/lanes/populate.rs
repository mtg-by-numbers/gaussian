//! `gx-front::lower::lanes::populate`: the word "populate" (CR 701.36a, 701.36b).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Keyword` with `action` `Populate` (`times` null or 1) by the ability's controller | `Effect::Populate(You)` | 701.36a |
//!
//! Refused by shape (never dropped): a repeat count other than one, an actor
//! other than the ability's controller (`shape:populate`). The token the copy
//! makes is named by a later instruction through the instruction's `Created`
//! result, which the compile path reads (`routine::created`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::player_set;
use crate::lower::{args, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["KeywordAction::Populate"];

/// This lane's hooks: the `Keyword` operation of the populate action.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "Keyword" {
        return None;
    }
    let p = a.get("action")?.get("Populate")?;
    Some((|| {
        let once = match p.get("times") {
            None | Some(Value::Null) => true,
            Some(t) => kind(t) == Some("Constant") && args(t).int() == Some(1),
        };
        match player_set(a.get("actor").unwrap_or(&Value::Null))? {
            PlayerSet::One(PlayerRef::You) if once => Ok(Effect::Populate(PlayerRef::You)),
            _ => Err(shape("populate")),
        }
    })())
}
