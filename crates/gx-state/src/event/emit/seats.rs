//! Designation, seat and tally folds.

use super::*;

impl Regions<'_> {
    // ------------------------------------------------ designations, seats, tallies

    pub(super) fn fold_designate(
        &mut self,
        ev: &Event,
        on: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = if on { K::Designate } else { K::Undesignate };
        if ev.seat() == SEAT_NONE {
            // Object designations (goad, suspect, commander) have no store bytes yet.
            return Err(EmitError::Unsupported(k));
        }
        let s = self.seat(ev, k)?;
        let id = (ev.c() & 0xff) as u8;
        let value = (ev.c() >> 8) as u8;
        match id {
            0..8 => {
                self.save_seat(s, seat_at::DESIGNATIONS, 1, ev.batch)?;
                let d = &mut self.seats[s].designations;
                if on {
                    *d |= 1 << id;
                } else {
                    *d &= !(1 << id);
                }
            }
            designation::SPEED => {
                self.save_seat(s, seat_at::SPEED, 1, ev.batch)?;
                self.seats[s].speed = if on { value } else { 0 };
            }
            _ => return Err(EmitError::BadOperand(k)),
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_seat_leaves(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SeatLeaves;
        let all = (1u32 << self.n) - 1;
        if ev.b & !all != 0 || ev.b == 0 {
            return Err(EmitError::BadOperand(k));
        }
        self.save_header(header_at::LEFT, 1, ev.batch)?;
        self.seat_fields[header_at::LEFT] |= ev.b as u8;
        Ok((
            ObjRef::NONE,
            Touched {
                seats: ev.b as u16,
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_tally(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Tally;
        let s = self.seat(ev, k)?;
        let id = (ev.c() & 0xff) as usize;
        if !(tally::FIRST..tally::HISTORY_FROM).contains(&id) {
            return Err(EmitError::BadOperand(k));
        }
        let n = (ev.c() >> 8) as u16;
        self.save_tally(s, id, ev.batch)?;
        self.history[s][id] = self.history[s][id].saturating_add(n);
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }
}
