//! The restriction classes a cast or activation's mana payment admits
//! (CR 106.6, 106.6a, 602.2b, 702.73a, 708.2a), for `canon_mana.rs`.
//! The masks are gx-core's own (`control::admit::{spell_mask, ability_mask}`), never a copy.

use std::mem::offset_of;

use gx_core::control::cast::autopay::plan::{Cand as PlanCand, MAX_CANDS};
use gx_core::control::{Ctx, Decision, Env, FrameKind, activate, admit, frame_at};
use gx_core::legal;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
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

    /// Matches `gx_core::control::admit::admit_slow`: handles `FrameKind::Cast`
    /// (face-down and changeling) and `FrameKind::Activate`.
    pub(super) fn cast_admit(&mut self, d: &Decision) -> u128 {
        if !self.book.has_restricted_mana() {
            return 0;
        }
        let (kind, slot, cost_only) = {
            let r = EmitStore::regions(self.g);
            let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
                return 0;
            };
            let off = usize::from(f.at) + offset_of!(CastFrame, obj);
            let Some(ob) = r.frames.get(off..off + 4) else {
                return 0;
            };
            let o = ObjRef::from_u32(u32::from_le_bytes(ob.try_into().unwrap()));
            let fl = r
                .frames
                .get(usize::from(f.at) + offset_of!(CastFrame, flags))
                .copied()
                .unwrap_or(0);
            (f.kind, o.slot, fl & activate::flag::COST_ONLY != 0)
        };
        let _ = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x);
        match kind {
            FrameKind::Cast => {
                let Some(sl) = EmitStore::regions(self.g)
                    .slots
                    .get(usize::from(slot))
                    .copied()
                else {
                    return 0;
                };
                let entry = chars::get(&self.d.view(), usize::from(slot));
                admit::spell_mask(self.book, &sl, entry.as_ref()).unwrap_or(0)
            }
            // A cost an instruction makes is no spell and no activation (CR 118.12, 106.6).
            FrameKind::Activate if cost_only => admit::cost_only_mask(self.book.mana_subtypes()),
            FrameKind::Activate => {
                let on_bf = {
                    let r = EmitStore::regions(self.g);
                    r.slots
                        .get(usize::from(slot))
                        .is_some_and(|sl| sl.zone == zone::battlefield(r.n))
                };
                let Some(e) = chars::get(&self.d.view(), usize::from(slot)) else {
                    return 0;
                };
                admit::ability_mask(self.book, &e, on_bf).unwrap_or(0)
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
#[path = "canon_mana_admit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "canon_mana_admit_double_tests.rs"]
mod double_tests;
