//! Seeding R, the slots a `chars` refresh walks (06 "Incremental behaviour"):
//! from the dirty summary, widened to every slot by the effects whose reach
//! a change can move.

use super::{CeEntry, Op, SLOT_INPUTS, View, ce, flag};
use crate::derive::{self, Facts, Refresh};
use gx_state::event::emit::ce_scope;

/// Whether an affected object of a `ce` scope that is not a filter has a
/// dirty input: a locked set's members (611.2c; REVIEW-main F13: a set id is
/// not a slot index) or the one object an ObjRef scope names.
fn scope_dirty(
    f: &Facts<'_>,
    dr: &gx_state::event::DerivedRegions<'_>,
    scope: u32,
    s: usize,
) -> bool {
    let dirty = |o: usize| dr.dirty_slot(o) & SLOT_INPUTS != 0;
    if let Some(set) = ce_scope::set(scope) {
        let w = s / 32;
        let words = f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]);
        return derive::members(words).any(dirty);
    }
    scope != ce_scope::NONE && f.resolve(scope).is_some_and(dirty)
}

/// Seeds R (set 0 of `sets`); returns whether R is every slot.
pub(super) fn seed(r: &mut Refresh<'_, '_, '_>, full: bool) -> bool {
    let s = r.parts.dr.s;
    let words = s / 32;
    let reach = |e: &CeEntry| e.scope == ce_scope::NONE && e.flags & flag::CDA == 0;
    let view_full = full || {
        let v = View {
            n: r.parts.n,
            s,
            generations: &[],
            sba_cand: &[],
            repl_index: &[],
            trig_index: &[],
            mana_potential: &[],
            chars: &[],
            ce_entries: r.parts.ce_entries,
            ce_orders: r.parts.ce_orders,
        };
        ce::entries(&v).any(|e| {
            let src = e.src as u16 as usize;
            let op = r.prog.part(e.routine, e.part).map(|p| p.op);
            let removes = op == Some(Op::RemoveAll);
            // A layer-2 control change moves its members between
            // controllers, which every "you control" filter reads: a dirty
            // source or affected object widens R to every slot (F18).
            let control = op == Some(Op::Control)
                && (r.parts.dr.dirty_slot(src) & SLOT_INPUTS != 0
                    || scope_dirty(r.facts, &r.parts.dr, e.scope, s));
            removes
                || control
                || e.flags & flag::FULL_WALK != 0
                || (reach(&e) && r.parts.dr.dirty_slot(src) & SLOT_INPUTS != 0)
        })
    };
    let set = r.work.sets.get_mut(..words).unwrap_or(&mut []);
    // A full R is every slot below `derived`'s mark (01 "Slot high-water mark").
    let hi = r.parts.dr.high();
    for (k, w) in set.iter_mut().enumerate() {
        let below = hi.saturating_sub(32 * k).min(32) as u32;
        *w = if view_full && below > 0 {
            u32::MAX >> (32 - below)
        } else {
            0
        };
    }
    if !view_full {
        // R from the dirty summary (03 "Incremental behaviour"): only the
        // slots it names can hold a dirty input, a word of 64 at a time.
        let dr = &r.parts.dr;
        for k in 0..dr.slot_words() {
            let mut m = dr.summary_word(k);
            while m != 0 {
                let si = 64 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if dr.dirty_slot(si) & SLOT_INPUTS != 0 {
                    derive::put(set, si, true);
                }
            }
        }
    }
    view_full
}
