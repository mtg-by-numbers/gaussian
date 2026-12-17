//! The restriction classes a cast or activation's mana payment admits
//! (CR 106.6, 106.6a, 602.2b, 702.73a, 708.2a), for `canon_mana.rs`.

use std::mem::offset_of;

use gx_core::control::cast::autopay::plan::{Cand as PlanCand, MAX_CANDS};
use gx_core::control::{Ctx, Decision, Env, FrameKind, activate, admit, frame_at};
use gx_core::legal;
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::Buffer;

use super::CanonSession;
use super::{LifeBudget, Multi, best_over};
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Mirrors `gx_core::control::admit::mask_with`, adding changeling creature
/// subtype classes when `all_creature` is true (CR 702.73a, 106.6).
fn mask_with<P: Program>(
    book: &P,
    (spell, ability): (Option<u16>, Option<u16>),
    on_bf: bool,
    subs: &[u16],
    all: bool,
) -> u128 {
    let list = book.mana_subtypes();
    let mut out = match (spell, ability) {
        (Some(t), _) => admit::mask(Some(t), None, subs, list),
        (_, Some(t)) => admit::mask_ability(t, on_bf, subs, list),
        _ => 0,
    };
    if !all || (spell.is_none() && ability.is_none()) {
        return out;
    }
    for (k, &e) in list.iter().take(64).enumerate() {
        let id = admit::entry_id(e);
        if id != 0
            && book.is_creature_subtype(id)
            && spell.map_or_else(
                || (on_bf || admit::entry_any_zone(e)) && admit::entry_pays_ability(e),
                |t| admit::entry_admits(e, t),
            )
        {
            out |= 1u128 << (64 + k as u32);
        }
    }
    out
}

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
            (d.seat, false, admit),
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
    /// (face-down and changeling) and non-`COST_ONLY` `FrameKind::Activate`.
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
                if sl.status & status::FACE_DOWN != 0 || sl.cast_as == cast_as::FACE_DOWN {
                    let t = self.book.face_down(sl.down).types;
                    return admit::mask(Some(t), None, &[], self.book.mana_subtypes());
                }
                let f = self.book.face(sl.card, sl.face);
                let subs = self.book.subtypes(sl.card, sl.face);
                let all = chars::get(&self.d.view(), usize::from(slot))
                    .map_or(f.keywords & kw::CHANGELING != 0, |e| {
                        e.flags & ch_flag::ALL_CREATURE_TYPES != 0
                    });
                mask_with(self.book, (Some(f.types), None), true, &subs, all)
            }
            FrameKind::Activate if !cost_only => {
                let on_bf = {
                    let r = EmitStore::regions(self.g);
                    r.slots
                        .get(usize::from(slot))
                        .is_some_and(|sl| sl.zone == zone::battlefield(r.n))
                };
                let Some(e) = chars::get(&self.d.view(), usize::from(slot)) else {
                    return 0;
                };
                let all = e.flags & ch_flag::ALL_CREATURE_TYPES != 0;
                let subs = chars::subtypes(self.book, &e);
                mask_with(self.book, (None, Some(chars::types(&e))), on_bf, &subs, all)
            }
            _ => 0,
        }
    }
}
