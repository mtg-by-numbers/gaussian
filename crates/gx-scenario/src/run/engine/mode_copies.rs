//! `gx-scenario::run::engine::mode_copies`: the modes of the spell being cast
//! that are written as copies next to each other, one for each time the mode
//! may be chosen (CR 700.2d, 107.18).

use super::{CoreEngine, Either, Game, Layout};
use crate::run::Refusal;
use gx_core::control::{DecisionKind, FrameKind, cast};
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::Program as _;

impl CoreEngine {
    /// Bit `m` set: mode `m` of the spell whose modes are being chosen is a
    /// further copy of mode `m - 1`; `0` when no mode is asked.
    pub fn mode_copies(&mut self) -> Result<u32, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.mode_copies(),
            Some(Either::N4(g)) => g.mode_copies(),
            Some(Either::N8(g)) => g.mode_copies(),
            None => Ok(0),
        }
    }
}

impl<G: Layout> Game<G> {
    fn mode_copies(&mut self) -> Result<u32, Refusal> {
        let Some(dec) = self.pending()?.filter(|d| d.kind == DecisionKind::Choose) else {
            return Ok(0);
        };
        if cast::asked(&mut *self.g, &self.prog, dec.frame) != Some(cast::Asked::Mode) {
            return Ok(0);
        }
        let r = self.g.regions();
        let at = usize::from(dec.frame) + core::mem::offset_of!(CastFrame, obj);
        let Some(obj) = gx_core::control::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Cast)
            .and_then(|_| r.frames.get(at..at + 4)?.try_into().ok())
        else {
            return Ok(0);
        };
        let slot = usize::from(ObjRef::from_u32(u32::from_le_bytes(obj)).slot);
        Ok(r.slots
            .get(slot)
            .and_then(|s| self.prog.spell(s.card, s.face))
            .map_or(0, |sp| self.prog.mode_same(sp.routine)))
    }
}
