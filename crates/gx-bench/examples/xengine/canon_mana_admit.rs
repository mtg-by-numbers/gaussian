//! The restriction classes a cast or activation's mana payment admits
//! (CR 106.6, 106.6a, 602.2b, 702.73a, 708.2a), for `canon_mana.rs`.
//! The masks are gx-core's own (`control::admit::{frame_mask, ability_mask}`), never a copy.

use gx_core::control::cast::autopay::plan::{Cand as PlanCand, MAX_CANDS};
use gx_core::control::{Ctx, Decision, Env, activate, admit, frame_at};
use gx_core::legal;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::CanonSession;
use super::{LifeBudget, Multi, best_over};
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

impl<P: Program> CanonSession<'_, P> {
    /// Whether the plan's first pass, with no source that sacrifices itself
    /// (`canon.rs` grain rule 2), pays the locked cost `pips` from the seat's
    /// ready mana abilities and pool: the test a hybrid way takes before the
    /// cost is locked (`canon_flex_announce.rs`; CR 107.4e, 601.2g).
    pub(in crate::canon_adapter) fn lean_pays(&mut self, d: &Decision, pips: [u8; 8]) -> bool {
        let mut codes = [0u32; 1024];
        let n = {
            let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
            let mut sink = legal::Sink::all(&mut codes[..]);
            activate::list_paying(&mut cx, d.seat, &mut sink);
            (sink.count() as usize).min(codes.len())
        };
        let admit = self.cast_admit(d);
        let pool = gx_core::mana::pool(self.g, d.seat);
        let mut cands = [PlanCand::EMPTY; MAX_CANDS];
        let mut multi = Multi::new();
        let mut budget = LifeBudget::default();
        let Some(k) = self.collect_window_cands(
            (d.seat, super::Sacrifice::No, admit),
            (Some(&pips), &pips),
            &codes[..n],
            &mut cands,
            &mut multi,
            &mut budget,
        ) else {
            return false;
        };
        if multi.over {
            return false;
        }
        let mut chosen = [false; MAX_CANDS];
        best_over(
            &pool,
            &pips,
            &mut cands[..k],
            &mut chosen[..k],
            &multi,
            admit,
        )
        .is_some()
    }

    /// The restricted mana that the frame of the decision `d` takes, as `gx_core::control::admit::admit` has it.
    pub(super) fn cast_admit(&mut self, d: &Decision) -> u128 {
        if !self.book.has_restricted_mana() {
            return 0;
        }
        let _ = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x);
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
            return 0;
        };
        let game = (r.n, &*r.slots, &*r.frames);
        admit::frame_mask(self.book, game, Some(&self.d.view()), f, 0).unwrap_or(0)
    }
}

#[cfg(test)]
#[path = "canon_mana_admit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "canon_mana_admit_double_tests.rs"]
mod double_tests;
