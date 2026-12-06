//! The restriction classes a cast's mana payment admits (CR 106.6, 106.6a),
//! for the canonical plan (`canon_mana.rs`).

use std::mem::offset_of;

use gx_core::control::admit;
use gx_core::control::{Decision, FrameKind, frame_at};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::ce::part::Program;

use super::CanonSession;

impl<P: Program> CanonSession<'_, P> {
    /// The restriction classes a cast's payment admits (CR 106.6, 106.6a): the
    /// spell's card types and subtypes decide which restricted units pay it.
    /// 0 for any other frame.
    pub(super) fn cast_admit(&mut self, d: &Decision) -> u128 {
        let (card, face) = {
            let r = EmitStore::regions(self.g);
            let Some(f) =
                frame_at(r.frames, r.control.used, d.frame).filter(|f| f.kind == FrameKind::Cast)
            else {
                return 0;
            };
            let off = usize::from(f.at) + offset_of!(CastFrame, obj);
            let Some(ob) = r.frames.get(off..off + 4) else {
                return 0;
            };
            let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
            let Some(sl) = r.slots.get(usize::from(o.slot)) else {
                return 0;
            };
            (sl.card, sl.face)
        };
        let f = self.book.face(card, face);
        let subs = self.book.subtypes(card, face);
        admit::mask(Some(f.types), None, &subs, self.book.mana_subtypes())
    }
}
