//! Designation, seat and tally folds.

use super::*;

/// `SeatLeaves` `cause` values (`docs/hld/spec/events.toml`): 0 is a game
/// loss (CR 104.3b to 104.3e, 104.3j; replaceable by "can't lose"), 1 is a
/// concession (CR 104.3a; cannot be prevented).
pub mod leave_cause {
    /// A seat loses the game (SBA or effect).
    pub const LOSE: u8 = 0;
    /// A seat concedes (CR 104.3a).
    pub const CONCEDE: u8 = 1;
}

/// The seats a game whose header names `n_seats` seats sets dirty when its
/// game fields change (`GameSetup`: seat count, starting seat, format,
/// autopay; 09 reads `n_seats` and the format as seat inputs): seats 0 to
/// `k - 1`, where `k` is `n` when `n_seats == 0` (matching view layouts'
/// `0 => N`) and `n_seats.min(n)` otherwise, capped at 16. `emit` uses it
/// for `GameSetup`, rollback for a restore of those header bytes, so an
/// undone setup dirties every seat whose range changed (W6-1).
pub(super) fn setup_seats(n_seats: u8, n: usize) -> u16 {
    let k = if n_seats == 0 {
        n
    } else {
        usize::from(n_seats).min(n)
    };
    ((1u32 << k.min(16)) - 1) as u16
}

/// The battle protector seat stored in bits 2 to 5 of `Slot.cmdr` (CR 310.9,
/// 310.9f, 310.9g): `0` means none; `1..=8` means seat `0..=7`.
#[inline]
pub const fn protector_of(cmdr: u8) -> Option<u8> {
    let v = (cmdr >> 2) & 0x0f;
    if v >= 1 && v <= 8 { Some(v - 1) } else { None }
}

/// Returns `cmdr` with bits 2 to 5 set to `seat + 1` (or `0` when `None`),
/// leaving the physical commander marker (bits 0-1) and reserve bits untouched.
#[inline]
pub const fn with_protector(cmdr: u8, seat: Option<u8>) -> u8 {
    let bits = match seat {
        Some(s) if s < 8 => (s + 1) << 2,
        _ => 0,
    };
    (cmdr & !0x3c) | bits
}

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ designations, seats, tallies

    pub(super) fn fold_designate(
        &mut self,
        ev: &Event,
        on: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = if on { K::Designate } else { K::Undesignate };
        if ev.seat() == SEAT_NONE {
            // The commander marker is bits 0-1 of `cmdr` (13, D20); a
            // battle's protector is bits 2-5 of `cmdr` (CR 310.9, transient).
            return match (ev.c() & 0xff) as u8 {
                designation::COMMANDER => self.commander_mark(ev, on, k),
                designation::PROTECTOR => self.protector_mark(ev, on, k),
                id if crate::facts::object_entry(id).is_some() => self.facts_mark(ev, on, k),
                _ => Err(EmitError::Unsupported(k)),
            };
        }
        let s = self.seat(ev, k)?;
        let id = (ev.c() & 0xff) as u8;
        let value = (ev.c() >> 8) as u8;
        // A kind of counter comes and goes as counters (`AddCounters`, CR 122.1), never as a mark.
        if crate::facts::seat_entry(id).is_some() && !crate::facts::id::is_counter(id) {
            return self.seat_fact(s, ev, on, k);
        }
        match id {
            0..8 => {
                self.save_seat(s, seat_at::DESIGNATIONS, 1, ev.batch)?;
                let d = &mut self
                    .seats
                    .get_mut(s)
                    .ok_or(EmitError::BadOperand(k))?
                    .designations;
                if on {
                    *d |= 1 << id;
                } else {
                    *d &= !(1 << id);
                }
            }
            designation::CMDR_RETURN => {
                self.commander_designate(s, value, on, k, ev.batch)?;
            }
            designation::SPEED => {
                self.save_seat(s, seat_at::SPEED, 1, ev.batch)?;
                self.seats.get_mut(s).ok_or(EmitError::BadOperand(k))?.speed =
                    if on { value } else { 0 };
            }
            _ => return Err(EmitError::BadOperand(k)),
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                marks: id == designation::CMDR_RETURN,
                ..Touched::default()
            },
        ))
    }

    /// `Designate` / `Undesignate` of [`designation::PROTECTOR`] on object `a`
    /// (CR 310.9, 310.9f, 310.9g): writes `seat + 1` (1 to N) into bits 2 to 5
    /// of `Slot.cmdr`, or clears them on `Undesignate`.
    fn protector_mark(
        &mut self,
        ev: &Event,
        on: bool,
        k: K,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let value = ((ev.c() >> 8) & 0xff) as u8;
        let seat = if on {
            if value == 0 || usize::from(value - 1) >= self.n {
                return Err(EmitError::BadOperand(k));
            }
            Some(value - 1)
        } else {
            None
        };
        self.save_slot(si, slot_at::CMDR, 1, ev.batch)?;
        if let Some(s) = self.slots.get_mut(si) {
            s.cmdr = with_protector(s.cmdr, seat);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_seat_leaves(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SeatLeaves;
        let all = (1u32 << self.n) - 1;
        // CR 800.4a: a seat that left no longer leaves again; cause is LOSE (0)
        // or CONCEDE (1).
        if ev.cause > leave_cause::CONCEDE
            || ev.b & !all != 0
            || ev.b == 0
            || ev.b & u32::from(self.header.seat_fields[header_at::LEFT]) != 0
        {
            return Err(EmitError::BadOperand(k));
        }
        self.save_header(header_at::LEFT, 1, ev.batch)?;
        // A seat that has left no longer draws: its drew-from-empty flag
        // (704.5b) is cleared with it, so the Sba pass does not see it again.
        // Every seat is saved before any is written: a stall part way
        // leaves the store as it was.
        let mut m = ev.b;
        while m != 0 {
            let s = m.trailing_zeros() as usize;
            m &= m - 1;
            self.save_seat(s, seat_at::FLAGS, 1, ev.batch)?;
        }
        self.left_departs_save(ev.batch)?;
        self.left_departs(ev.b as u8);
        let mut m = ev.b;
        while m != 0 {
            let s = m.trailing_zeros() as usize;
            m &= m - 1;
            if let Some(seat) = self.seats.get_mut(s) {
                seat.flags &= !zone::DREW_EMPTY;
            }
        }
        self.header.seat_fields[header_at::LEFT] |= ev.b as u8;
        Ok((
            ObjRef::NONE,
            Touched {
                seats: ev.b as u16,
                ..Touched::default()
            },
        ))
    }

    /// `TailOwed` (CR 800.4a; 13 "Split departure"): `b` 1 sets the seat
    /// header's departure-tail-owed bit, in the first batch of a split
    /// departure; `b` 0 clears it, in the last. Setting a set bit or
    /// clearing a clear one is refused, so each split pairs one of each.
    pub(super) fn fold_tail_owed(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::TailOwed;
        let flags = self.header.seat_fields.get(header_at::FLAGS).copied();
        let owed = flags.ok_or(EmitError::BadOperand(k))? & verify::TAIL_OWED != 0;
        if ev.b > 1 || (ev.b == 1) == owed {
            return Err(EmitError::BadOperand(k));
        }
        self.save_header(header_at::FLAGS, 1, ev.batch)?;
        if let Some(fl) = self.header.seat_fields.get_mut(header_at::FLAGS) {
            *fl ^= verify::TAIL_OWED;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `SbaChecked` (CR 704.5b; 09 "Data"): the state-based check read the
    /// drew-from-empty flags of the seats in mask `a` and clears them in its
    /// own batch, whether or not a seat's `SeatLeaves` survives, so a seat
    /// that could not lose then does not lose later. Every seat is saved
    /// before any is written.
    pub(super) fn fold_sba_checked(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let all = (1u32 << self.n) - 1;
        if ev.a & !all != 0 || ev.a == 0 {
            return Err(EmitError::BadOperand(K::SbaChecked));
        }
        let seats = |mut m: u32| {
            core::iter::from_fn(move || {
                (m != 0).then(|| {
                    let s = m.trailing_zeros() as usize;
                    m &= m - 1;
                    s
                })
            })
        };
        for s in seats(ev.a) {
            self.save_seat(s, seat_at::FLAGS, 1, ev.batch)?;
        }
        for s in seats(ev.a) {
            if let Some(seat) = self.seats.get_mut(s) {
                seat.flags &= !zone::DREW_EMPTY;
            }
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: ev.a as u16,
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_tally(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Tally;
        let s = self.seat(ev, k)?;
        let id = (ev.c() & 0xff) as usize;
        // gx-core writes the move tallies, which need types (D-M1P-TALLY2).
        let moved = id == tally::CREATURES_DIED || id == tally::NONLAND_ENTERED;
        if !moved && !(tally::FIRST..tally::COUNT).contains(&id) {
            return Err(EmitError::BadOperand(k));
        }
        let n = (ev.c() >> 8) as u16;
        self.save_tally(s, id, ev.batch)?;
        if let Some(t) = self.history.get_mut(s).and_then(|h| h.get_mut(id)) {
            // CR 500.1: what is kept of earlier turns is set, not added to.
            *t = if id >= tally::HISTORY_FROM {
                n
            } else {
                t.saturating_add(n)
            };
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    /// `GameSetup` (CR 103.1, 103.2, 103.4): writes the header's seat count
    /// (`c` low byte, 1 to N), starting seat (`seat`), format row (`c`
    /// bits 8 to 15) and the `autopay` game option (`c` bit 16, the seat
    /// header's `flags` bit 2; 05 "Automatic payment"), so `control::game`
    /// records them through `emit`. A
    /// nonzero `b` is the starting life every seat of the game begins with
    /// (103.4): a set, not a gain (119.1), so no `LIFE_GAINED` tally moves;
    /// 0 leaves life as it is. Every save comes before the first write.
    pub(super) fn fold_game_setup(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::GameSetup;
        let seats = (ev.c() & 0xff) as usize;
        let start = ev.seat() as usize;
        if seats == 0
            || seats > self.n
            || seats > self.seats.len()
            || start >= seats
            || ev.c() >> 17 != 0
        {
            return Err(EmitError::BadOperand(k));
        }
        let life = i32::try_from(ev.b).map_err(|_| EmitError::BadOperand(k))?;
        // The seat count the header held before this write: every seat it
        // covered loses the game fields below, so each is dirty (rollback
        // unions both counts, `marks.rs`).
        let prev = self
            .header
            .seat_fields
            .get(header_at::N_SEATS)
            .copied()
            .unwrap_or(0);
        self.save_header(header_at::N_SEATS, 2, ev.batch)?;
        self.save_header(header_at::FORMAT, 2, ev.batch)?;
        if life != 0 {
            for s in 0..seats {
                self.save_seat(s, seat_at::LIFE, 4, ev.batch)?;
            }
        }
        for (at, v) in [
            (header_at::N_SEATS, seats as u8),
            (header_at::STARTING, start as u8),
            (header_at::FORMAT, (ev.c() >> 8) as u8),
        ] {
            if let Some(b) = self.header.seat_fields.get_mut(at) {
                *b = v;
            }
        }
        let autopay = if ev.c() >> 16 & 1 != 0 {
            verify::AUTOPAY
        } else {
            0
        };
        if let Some(fl) = self.header.seat_fields.get_mut(header_at::FLAGS) {
            *fl = *fl & !verify::AUTOPAY | autopay;
        }
        // Every seat in the game is dirty: the format (`GAME`) is a seat
        // input of 704.6c even when no life is set (09), and
        // so is every seat the prior count covered, which this setup drops
        // (`setup_seats` reads 0 as all N, CR 103.1).
        let touched = Touched {
            seats: setup_seats(prev, self.n) | setup_seats(seats as u8, self.n),
            ..Touched::default()
        };
        if life != 0 {
            for seat in self.seats.iter_mut().take(seats) {
                seat.life = life;
            }
        }
        Ok((ObjRef::NONE, touched))
    }
}

#[cfg(test)]
mod tests {
    use super::setup_seats;

    #[test]
    fn setup_seats_treats_zero_as_all() {
        assert_eq!(setup_seats(0, 4), 0b1111);
        assert_eq!(setup_seats(2, 4), 0b11);
        assert_eq!(setup_seats(9, 4), 0b1111);
    }
}
