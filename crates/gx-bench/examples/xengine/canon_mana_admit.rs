//! The restriction classes a cast or activation's mana payment admits
//! (CR 106.6, 106.6a, 602.2b, 702.73a, 708.2a), for `canon_mana.rs`.
//! The masks are gx-core's own (`control::admit::{spell_mask, ability_mask}`), never a copy.

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, activate, admit, frame_at};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::CanonSession;

impl<P: Program> CanonSession<'_, P> {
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
                let entry = chars::get(&self.d.view(), usize::from(slot));
                admit::spell_mask(self.book, &sl, entry.as_ref()).unwrap_or(0)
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
