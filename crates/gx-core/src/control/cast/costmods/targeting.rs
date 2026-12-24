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
use gx_prog::spell::Pips;
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;
use gx_view::derive::Program;

/// The seats are the values below this: a target past it is an object (`exec::SEAT_LIMIT`).
const SEAT_LIMIT: u32 = 0x1_0000;

/// Whether a row with these `flags` applies once however many targets pass its filter: one
/// effect about the spell, not an ability of each object (CR 601.2f, 113.10).
fn once(flags: u16) -> bool {
    // Wrong (scenario mutants): an effect about the spell applies for each target that passes;
    // an ability each target has applies once in all.
    (flags & flag::ONCE_PER_SPELL != 0 && !gx_state::mutant::on("cost-targets-counted-each"))
        || gx_state::mutant::on("cost-targets-counted-once")
}

/// How often each kept row applies for the spell's targets, at its row's place.
pub(super) type Hits = [u8; MAX_ACTIVE];

/// The [`flag::TARGETING`] modifiers among the kept rows, each at its row's place.
type Mods<'p> = [Option<&'p CostMod>; MAX_ACTIVE];

impl Active {
    /// For each kept row, how often it applies for the distinct object targets of the
    /// spell `o` that pass its filter when the row is a [`flag::TARGETING`] one, else 0:
    /// once for each, or once in all ([`flag::ONCE_PER_SPELL`]).
    pub(super) fn target_hits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        o: ObjRef,
    ) -> Result<Hits, StepError> {
        let mut hits = [0u8; MAX_ACTIVE];
        let mods = self.targeting(cx.env.derive.prog);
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
            self.hit(cx, ObjRef::from_u32(t), &mods, &mut hits)?;
        }
        Ok(hits)
    }

    /// The kept rows whose filter tests the spell's targets, each at its place.
    fn targeting<'p>(&self, prog: &'p dyn Program) -> Mods<'p> {
        let mut mods: Mods<'p> = [None; MAX_ACTIVE];
        for (slot, r) in mods.iter_mut().zip(self.rows.iter().take(self.n)) {
            *slot = prog
                .cost_mods(r.card, r.meta & 15)
                .get(usize::from(r.meta >> 4))
                .filter(|m| m.flags & flag::TARGETING != 0);
        }
        mods
    }

    /// Counts the target `r` in `hits` for each row of `mods` whose filter it passes.
    fn hit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        r: ObjRef,
        mods: &Mods<'_>,
        hits: &mut Hits,
    ) -> Result<(), StepError> {
        let live = {
            let slots = cx.g.regions().slots;
            store::resolve(slots, r)
                .and_then(|si| slots.get(usize::from(si)))
                .is_some_and(|s| s.status & status::PHASED_OUT == 0)
        };
        if !live {
            return Ok(());
        }
        let (cand, _) = self.object_candidate(cx, r)?;
        for ((h, m), row) in hits.iter_mut().zip(mods).zip(&self.rows) {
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
                *h = if once(m.flags) {
                    1
                } else {
                    h.saturating_add(1)
                };
            }
        }
        Ok(())
    }

    /// What the target `r` would add to the cost of a spell whose other targets give `before`
    /// (CR 601.2f): what [`Active::apply`] adds for the hits that are new, so nothing for a row
    /// that applies once and has; and the hits with it. A row that spares its own source ("other" spells) is
    /// left out, so it may be too little, never too much.
    pub(super) fn added_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        r: ObjRef,
        before: &Hits,
    ) -> Result<(Pips, Hits), StepError> {
        let mods = self.targeting(cx.env.derive.prog);
        let mut hits = *before;
        self.hit(cx, r, &mods, &mut hits)?;
        let new = hits.iter().zip(before).map(|(h, b)| h.saturating_sub(*b));
        let mut inc: Pips = [0; 8];
        for ((n, m), row) in new.zip(mods).zip(&self.rows) {
            let tax = |m: &&CostMod| {
                m.grant == 0 && m.flags & (flag::OTHER | flag::INCREASE) == flag::INCREASE
            };
            if let Some(m) = m.filter(tax) {
                let scale = row.scale.saturating_mul(n);
                super::typed::add_mod_pips(m, scale, (&mut inc, &mut [0; 8], &mut [0; 8]));
            }
        }
        Ok((inc, hits))
    }
}
