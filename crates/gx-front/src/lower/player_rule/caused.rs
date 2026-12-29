//! `gx-front::lower::player_rule::caused`: what some spells and abilities can't cause a player to do (CR 101.2,
//! 614.17): `PlayerRule::CantBeCaused`, an act and the spells and abilities that can't cause it.
//!
//! Lowered: a sacrifice of any permanents or of those a filter names, a discard, and the exile of permanents a
//! filter names. Refused by name: a search (`shape:caused search`), and any other act or member
//! (`shape:caused act`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, shape};
use super::{filter, only};
use crate::json::Value;
use gx_ir::filter::{Filter, StackAbility};
use gx_ir::rule::{Act, Rule};

/// The rule that `v`, the arguments of a `CantBeCaused`, makes for the player of its static.
pub(super) fn rule(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("caused act");
    super::super::statics::check_keys(v, &["action", "by"]).map_err(|_| bad())?;
    let act = act(v.get("action").ok_or_else(bad)?)?;
    let (by, mut is) = super::super::flow::cause_of(v.get("by").ok_or_else(bad)?)?;
    // A cause that uses no stack is described by who controls it alone (CR 605.3b).
    let is = match (is.pop(), is.is_empty()) {
        (None, _) => None,
        (Some(f @ Filter::StackAbility(StackAbility::Triggered)), true) => Some(f),
        _ => return Err(shape("event cause")),
    };
    Ok(Rule::CantBeCaused(act, by, is))
}

/// What can't be caused.
fn act(v: &Value) -> Result<Act, Refusal> {
    match (v.str(), only(v)) {
        (Some("DiscardCards"), _) => Ok(Act::Discard),
        (Some("SearchLibraries"), _) => Err(shape("caused search")),
        (_, Some(("ExileObjects", f))) => filter(f).map(Act::Exile),
        (_, Some(("Sacrifice", s))) => {
            super::super::statics::check_keys(s, &["objects", "paying"])?;
            // "To pay" some cost is another rule: nobody's effect causes that.
            if s.get("paying").is_some_and(|p| !p.is_null()) {
                return Err(shape("caused act"));
            }
            // Refused by name: a mana ability activated while such a spell resolves would count as caused by it.
            Err(shape("sacrifice that can't be caused, beside a cost"))
        }
        _ => Err(shape("caused act")),
    }
}
