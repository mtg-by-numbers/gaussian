//! `gx-scenario::run::engine::mutant::m1_counters`: the wrong engines of the
//! CHUNK-m1counters lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.
//!
//! - `StunNeverReplaces`: a permanent with a stun counter untaps like any
//!   other, so the counter never holds it tapped (CR 122.1d).
//! - `RemoveCounterFree`: a "remove a counter from the source" cost is
//!   payable with no counter on the source (CR 602.2b, 122.6); the
//!   scenario program builds the leg as a no-op add (`program::words`).

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, status};
use gx_view::sba_cand::counter::{self, STUN};
use std::any::Any;

group! {
    M1Counters;
    /// A permanent with a stun counter untaps like any other: the counter
    /// never replaces the untap (CR 122.1d).
    StunNeverReplaces,
    /// "Remove a counter from the source" is payable with no counter on it
    /// (CR 602.2b, 122.6).
    RemoveCounterFree,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::StunNeverReplaces, &["122.1d"])];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RemoveCounterFree,
    &["602.2b"],
    &["remove-a-counter-as-a-cost", "a-named-counter-is-put-and-removed-as-a-cost"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::StunNeverReplaces, "gx-core::stun")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): it reads no earlier store, so no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// CR 122.1d: clears the tapped bit of every permanent that holds a stun
    /// counter, as though the counter never replaced an untap.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::StunNeverReplaces {
            return Ok(());
        }
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        for i in 0..r.slots.len() {
            let Some(s) = r.slots.get(i) else {
                continue;
            };
            if s.zone != bf || s.status & status::TAPPED == 0 {
                continue;
            }
            if counter::counters_in(r.counter_spill, s, STUN) > 0
                && let Some(s) = r.slots.get_mut(i)
            {
                s.status &= !status::TAPPED;
            }
        }
        Ok(())
    }
}
