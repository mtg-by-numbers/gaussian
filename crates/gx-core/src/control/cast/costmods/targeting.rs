//! `gx-core::control::cast::costmods::targeting`: a cost modifier of "spells that
//! target <objects>" (`flag::TARGETING`; CR 115.1, 601.2c, 601.2f).
//!
//! Its filter tests the spell's targets, not the spell. Targets are chosen before
//! the total cost is set (CR 601.2c, 601.2f), so the count is read where the spell
//! is on the stack: one application of the modifier for each distinct object target
//! that passes its filter (each granted ability of each such object applies once,
//! CR 113.10, 118.7). A player is not an object target, and a target that has left
//! or is phased out passes nothing.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use super::{Active, MAX_ACTIVE};
use crate::control::{Ctx, GameStore, StepError};
use gx_prog::costmod::{CostMod, flag};
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;

/// The seats are the values below this: a target past it is an object (`exec::SEAT_LIMIT`).
const SEAT_LIMIT: u32 = 0x1_0000;

impl Active {
    /// For each kept row, how many distinct object targets of the spell `o` pass
    /// its filter when the row is a [`flag::TARGETING`] one, else 0.
    pub(super) fn target_hits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        o: ObjRef,
    ) -> Result<[u8; MAX_ACTIVE], StepError> {
        let prog = cx.env.derive.prog;
        let mut hits = [0u8; MAX_ACTIVE];
        let mut mods: [Option<&CostMod>; MAX_ACTIVE] = [None; MAX_ACTIVE];
        for (slot, r) in mods.iter_mut().zip(self.rows.iter().take(self.n)) {
            *slot = prog
                .cost_mods(r.card, r.meta & 15)
                .get(usize::from(r.meta >> 4))
                .filter(|m| m.flags & flag::TARGETING != 0);
        }
        if mods.iter().all(Option::is_none) {
            return Ok(hits);
        }
        // Every entry of the run: an "X target" run word's picks pass eight (CR 601.2c).
        let (ts, n) = super::super::targets_run(cx.g, o);
        let ts = ts.get(..n).unwrap_or(&[]);
        for (k, &t) in ts.iter().enumerate() {
            if t == UNCHOSEN || t < SEAT_LIMIT || ts.iter().take(k).any(|&x| x == t) {
                continue;
            }
            let r = ObjRef::from_u32(t);
            let live = {
                let slots = cx.g.regions().slots;
                store::resolve(slots, r)
                    .and_then(|si| slots.get(usize::from(si)))
                    .is_some_and(|s| s.status & status::PHASED_OUT == 0)
            };
            if !live {
                continue;
            }
            let (cand, _) = self.object_candidate(cx, r)?;
            for ((h, m), row) in hits.iter_mut().zip(&mods).zip(&self.rows) {
                let Some(m) = m else { continue };
                let mut fx = FilterCx {
                    controller: row.ctl,
                    source: 0,
                    attached: 0,
                    source_card: 0,
                    ..FilterCx::default()
                };
                crate::chosen::set_cx(&mut fx, row.chosen);
                // Wrong (scenario mutant): each target counts, passing or not.
                let pass = gx_state::mutant::on("cost-targets-filter-ignored")
                    || pf::test(&m.filter, &cand, &fx);
                if pass {
                    *h = h.saturating_add(1);
                }
            }
        }
        // Wrong (scenario mutant): the modifier applies once however many targets pass.
        if gx_state::mutant::on("cost-targets-counted-once") {
            for h in &mut hits {
                *h = (*h).min(1);
            }
        }
        Ok(hits)
    }
}
