//! The face folds (11 "Face changes"): `TurnFaceUp`, `TurnFaceDown` and
//! `SetFace`. Each keeps the object (same incarnation, CR 712.15, 708.8);
//! `SetFace` gives it a new timestamp (CR 613.7g). The legality checks of
//! 11's table are tests in the op (`gx-core::exec`); a fold only refuses a
//! bad operand.

use super::*;

/// `SetFace` `cause`: the face-change code (11 "Decisions", D5).
pub mod face_change {
    /// Transform a double-faced permanent (CR 701.27).
    pub const TRANSFORM: u8 = 0;
    /// Convert a double-faced permanent (CR 701.28).
    pub const CONVERT: u8 = 1;
    /// Flip a flip card (CR 710); one way only (710.4).
    pub const FLIP: u8 = 2;
    /// Meld (CR 701.37). Not built: refused.
    pub const MELD: u8 = 3;
    /// Merge (CR 731). Not built: refused.
    pub const MERGE: u8 = 4;
    /// Unlock a door (CR 709.5). Not built: refused.
    pub const UNLOCK: u8 = 5;
    /// Day and night (CR 732). Not built: refused.
    pub const DAY_NIGHT: u8 = 6;
}

impl<B: MarkOps> Regions<'_, B> {
    /// `TurnFaceUp` (CR 708.8, 702.37e): the permanent is face up, its
    /// profile gone, its identity known to every seat; a double-faced one
    /// turns up front face up (712.12a).
    pub(super) fn fold_turn_face_up(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        // A face-up permanent stays as it is (the op tests first).
        if self.slot_status(si, ev)? & status::FACE_DOWN == 0 {
            return Ok(touched(si));
        }
        self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
        self.save_slot(si, slot_at::KNOWN, 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(si, slot_at::DOWN, 1, ev.batch)?;
        let all = ((1u32 << self.n) - 1) as u8;
        let s = self.slot_mut(si, ev)?;
        s.status &= !status::FACE_DOWN;
        s.down = 0;
        s.known = all;
        if s.status & (status::TOKEN | status::COPY) == 0 {
            s.face = 0;
        }
        Ok(touched(si))
    }

    /// `TurnFaceDown` (CR 708.2, 701.40, 701.58): the permanent is face down
    /// with profile `cause` (0 the plain 2/2 of 708.2a); only its controller
    /// knows what it is (708.5).
    pub(super) fn fold_turn_face_down(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        if self.slot_status(si, ev)? & status::FACE_DOWN != 0 {
            return Ok(touched(si));
        }
        self.save_slot(si, slot_at::KNOWN, 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(si, slot_at::DOWN, 1, ev.batch)?;
        let s = self.slot_mut(si, ev)?;
        s.status |= status::FACE_DOWN;
        s.down = ev.cause;
        s.known = (1u32 << s.controller()) as u8;
        Ok(touched(si))
    }

    /// `SetFace` (11 "Face changes"): face `c` is up, with a new timestamp
    /// (CR 613.7g, 712.15). Transform and convert toggle `TRANSFORMED`;
    /// flip sets `FLIPPED` (710.4). Meld, merge, unlock and day-night are
    /// not built and refused.
    pub(super) fn fold_set_face(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SetFace;
        let si = self.live(ev.a)?;
        let face = u8::try_from(ev.c()).map_err(|_| EmitError::BadOperand(k))?;
        let bit = match ev.cause {
            face_change::TRANSFORM | face_change::CONVERT => status::TRANSFORMED,
            face_change::FLIP => status::FLIPPED,
            _ => return Err(EmitError::BadOperand(k)),
        };
        self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        self.save_slot(si, slot_at::FACE, 1, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(si, slot_at::TIMESTAMP, 4, ev.batch)?;
        let ts = *self.next_ts;
        let s = self.slot_mut(si, ev)?;
        s.face = face;
        s.timestamp = ts;
        if bit == status::FLIPPED {
            s.status |= bit;
        } else {
            s.status ^= bit;
        }
        *self.next_ts = ts.wrapping_add(1);
        Ok(touched(si))
    }
}

impl<B: MarkOps> Regions<'_, B> {
    fn slot_status(&self, si: usize, ev: &Event) -> Result<u16, EmitError> {
        self.slots
            .get(si)
            .map(|s| s.status)
            .ok_or(EmitError::Stale(ev.a))
    }

    fn slot_mut(&mut self, si: usize, ev: &Event) -> Result<&mut Slot, EmitError> {
        self.slots.get_mut(si).ok_or(EmitError::Stale(ev.a))
    }
}

fn touched(si: usize) -> (ObjRef, Touched) {
    (
        ObjRef::NONE,
        Touched {
            slot: Some(si as u16),
            ..Touched::default()
        },
    )
}
