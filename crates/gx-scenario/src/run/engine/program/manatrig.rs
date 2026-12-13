//! `gx-scenario::run::engine::program::manatrig`: the scenario program's
//! "tapped for mana" fact (CR 106.12a).
//!
//! `Program::has_mana_trigger` gates the mana potential's extra unit
//! (`gx-core::control::activate::potential::manatrig`) and the engine's
//! at-once hook, so a game whose card table has no such trigger pays one flag
//! test. The flag is read from the defs, not from the built rows, so a mutant
//! that drops a row's marker does not also take the potential down with it.

use super::super::mutant::Mutation;
use crate::dsl::Def;
/// Whether any def names a `triggered-tapped-for-mana` or `triggered you-sacrifice-mana` ability.
///
/// `PotentialMissesForManaTrigger` is the wrong engine that leaves the
/// trigger's mana out of the potential (CR 601.2g broken).
pub(super) fn flag(defs: &[&Def], mutation: Mutation) -> bool {
    mutation != Mutation::PotentialMissesForManaTrigger
        && defs.iter().any(|d| {
            d.triggered
                .iter()
                .any(|t| matches!(t.on.as_str(), "tapped-for-mana" | "you-sacrifice-mana"))
        })
}
