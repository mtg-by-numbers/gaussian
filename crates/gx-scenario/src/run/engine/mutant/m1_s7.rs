//! `gx-scenario::run::engine::mutant::m1_s7`: the wrong engines of the
//! M1S-7 lane (the damage-history filter atom, CR 120.2a, 510.2).

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use std::any::Any;

group! {
    M1S7;
    /// The source's per-turn damage record is lost: every `DAMAGE_SEAT` row
    /// reads as an empty seat mask after each action, so the history filter's
    /// mask is 0 and no controller was ever "dealt combat damage by it".
    DamageSeatRecordIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DamageSeatRecordIgnored,
    &["120.4"],
    &["combat-damage-this-turn-filters-a-set"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::DamageSeatRecordIgnored, "gx-core::marks")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook only, which empties the record.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// CR 510.2 broken: every live damage record is emptied after the action
    /// that wrote it, so the filter reads no seat.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let r = g.g.regions();
        for i in gx_core::marks::used_rows(r.links_free, r.links.len()).collect::<Vec<_>>() {
            if let Some(rec) = r.links.get_mut(i)
                && rec.link == gx_core::marks::link::DAMAGE_SEAT
            {
                rec.value = 0;
            }
        }
        Ok(())
    }
}
