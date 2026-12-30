//! Commander bookkeeping in the folds (13 "Algorithms"; CR 903.8, 903.9a).
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md),
//! [09-sba.md](../../../../../docs/hld/09-sba.md) ("704.6d is edge-triggered").
//!
//! - The tax count: `CastCommitted` with cause [`cast_zone::COMMAND`] adds one
//!   to the owner's `cmd_casts[k]` for the commander marker `k` (CR 903.8).
//! - The pending-return bits: a `ZoneMove` of a `cmdr`-marked slot sets its
//!   owner's bit for that commander when the destination is a graveyard or
//!   exile, and clears it for any other destination (CR 903.9a, 704.6d).
//! - `Designate` / `Undesignate` with [`designation::CMDR_RETURN`] set or
//!   clear those bits; the `Sba` gather clears what it offers.
//!
//! Every helper saves before the caller writes (all or nothing). The
//! byte offsets come from the generated `SeatCmdr` record (13-seat-cmdr.toml)
//! inside the seat record's `commander` part (01-seat.toml).

use core::mem::offset_of;

use super::*;
use crate::event::cast_zone;
use crate::store::d13_multiplayer::SeatCmdr;

/// Seat-record byte of the commander part's `cmd_casts[0]` (13-seat-cmdr).
pub const CASTS_AT: usize = seat_at::COMMANDER + offset_of!(SeatCmdr, cmd_casts_0);
/// Seat-record byte of the commander part's `cmdr_flags` (13-seat-cmdr).
pub const FLAGS_AT: usize = seat_at::COMMANDER + offset_of!(SeatCmdr, cmdr_flags);
/// Seat-record byte of the commander part's `identity` (13-seat-cmdr).
pub const IDENTITY_AT: usize = seat_at::COMMANDER + offset_of!(SeatCmdr, identity);
/// Offset of `identity` within the commander part.
const IDENTITY: usize = offset_of!(SeatCmdr, identity);
/// Offset of `cmd_casts[0]` within the commander part.
const CASTS: usize = offset_of!(SeatCmdr, cmd_casts_0);
/// Offset of `cmdr_flags` within the commander part.
const FLAGS: usize = offset_of!(SeatCmdr, cmdr_flags);

/// The commander index (0 or 1) a slot's `cmdr` marker names, or `None`
/// for an unmarked slot (13 "Commander marker"; D20).
pub const fn index_of(cmdr: u8) -> Option<usize> {
    match cmdr & 3 {
        1 => Some(0),
        2 => Some(1),
        _ => None,
    }
}

/// Which commander of its owner the object in `slot` is (CR 903.3), the one place that says so: a token or a copy
/// never is one (CR 903.3a, 707.2), but a merged permanent with a commander among its cards is, a token on top or
/// not (CR 903.3c). It is asked of the marker first: a game with no commander stops there.
#[inline]
pub fn of(slot: &Slot) -> Option<usize> {
    let made = |s: &Slot| {
        s.status & (status::TOKEN | status::COPY) != 0
            // Engine point (CR 903.3c): wrong, a merged token is no commander whatever card is under it.
            && (s.pile == 0 || crate::mutant::on("commander-under-a-token-forgotten"))
    };
    index_of(slot.cmdr).filter(|_| !made(slot))
}

/// The `cmdr_flags` pending-return bit of commander index `k` (bits 1 and 2,
/// 13-seat-cmdr; CR 903.9a).
pub const fn return_bit(k: usize) -> u8 {
    2 << (k & 1)
}

/// Seat `s`'s casts of commander `k` from the command zone (CR 903.8).
pub fn casts(seat: &Seat, k: usize) -> u8 {
    seat.commander.get(CASTS + (k & 1)).copied().unwrap_or(0)
}

/// The times seat `s` cast a commander from the command zone (CR 903.8, 601.2i),
/// both commanders added: a count of casts, whatever they cost.
pub fn total_casts(seat: &Seat) -> u32 {
    let n = u32::from(casts(seat, 0)) + u32::from(casts(seat, 1));
    // Engine point: the number read is the tax (2 for each cast), not the casts.
    if crate::mutant::on("commander-casts-read-the-tax") {
        n * 2
    } else {
        n
    }
}

/// Seat `s`'s `cmdr_flags` byte (13-seat-cmdr).
pub fn flags(seat: &Seat) -> u8 {
    seat.commander.get(FLAGS).copied().unwrap_or(0)
}

/// Seat `s`'s commanders' colour identity, WUBRG bits (13-seat-cmdr; CR
/// 903.4): 0 for a seat with no commander (CR 903.4f).
pub fn identity(seat: &Seat) -> u8 {
    seat.commander.get(IDENTITY).copied().unwrap_or(0)
}

/// Whether seat `s` has designated a commander (CR 903.3; 13-seat-cmdr `cmd_card`).
pub fn has(seat: &Seat) -> bool {
    const CARD: usize = offset_of!(SeatCmdr, cmd_card_0);
    let cards = seat.commander.get(CARD..CARD + 4);
    cards.is_some_and(|c| c.iter().any(|&b| b != 0))
}

/// Whether zone `z` is a graveyard or exile at `n` seats (CR 903.9a).
pub const fn returns_from(z: u8, n: usize) -> bool {
    ((z as usize) < 3 * n && z % 3 == 2) || z == zone::exile(n)
}

impl<B: MarkOps> Regions<'_, B> {
    fn set_cmdr_byte(&mut self, s: usize, off: usize, v: u8) {
        if let Some(b) = self.seats.get_mut(s).and_then(|x| x.commander.get_mut(off)) {
            *b = v;
        }
    }

    /// `CastCommitted`'s commander part (CR 903.8): a spell in slot `si`
    /// cast from the command zone with a `cmdr` marker adds one to its
    /// owner's count for that commander. Saves, then writes; returns the
    /// owner's seat bit, or 0 when nothing changed.
    pub(super) fn commander_cast(&mut self, si: usize, ev: &Event) -> Result<u16, EmitError> {
        // Engine point: a commander cast from any zone adds to the count.
        if ev.cause != cast_zone::COMMAND && !crate::mutant::on("commander-casts-count-the-hand") {
            return Ok(0);
        }
        let Some(sl) = self.slots.get(si) else {
            return Err(EmitError::BadOperand(K::CastCommitted));
        };
        let (Some(k), owner) = (index_of(sl.cmdr), sl.owner() as usize) else {
            return Ok(0);
        };
        let Some(seat) = self.seats.get(owner) else {
            return Err(EmitError::BadOperand(K::CastCommitted));
        };
        let before = casts(seat, k);
        self.save_seat(owner, CASTS_AT + k, 1, ev.batch)?;
        self.set_cmdr_byte(owner, CASTS + k, before.saturating_add(1));
        Ok(1 << owner)
    }

    /// The pending-return bit a move of slot `si` to `to` leaves (CR 903.9a):
    /// `(owner, new flags)` when it changes, saved but not yet written.
    pub(super) fn commander_move_save(
        &mut self,
        si: usize,
        to: u8,
        batch: u16,
        create: bool,
    ) -> Result<Option<(usize, u8)>, EmitError> {
        let Some(sl) = self.slots.get(si).filter(|_| !create) else {
            return Ok(None);
        };
        let (Some(k), owner) = (of(sl), sl.owner() as usize) else {
            return Ok(None);
        };
        let Some(seat) = self.seats.get(owner) else {
            return Ok(None);
        };
        let old = flags(seat);
        let new = if returns_from(to, self.n) {
            // Engine point: the return is never recorded as offered.
            if crate::mutant::on("commander-return-not-recorded") {
                old
            } else {
                old | return_bit(k)
            }
        } else {
            old & !return_bit(k)
        };
        if new == old {
            return Ok(None);
        }
        self.save_seat(owner, FLAGS_AT, 1, batch)?;
        Ok(Some((owner, new)))
    }

    /// Writes what [`Self::commander_move_save`] saved.
    pub(super) fn commander_move_put(&mut self, put: Option<(usize, u8)>) -> u16 {
        match put {
            Some((owner, v)) => {
                self.set_cmdr_byte(owner, FLAGS, v);
                1 << owner
            }
            None => 0,
        }
    }

    /// `Designate` / `Undesignate` of [`designation::COMMANDER`] on object
    /// `a` (CR 903.3, D20): sets the slot's `cmdr` marker to the value (1 or
    /// 2: commander 0 or 1) and the owner's `cmd_card[k]` to its card id, or
    /// clears the marker. A token or a copy is never a commander (13).
    pub(super) fn commander_mark(
        &mut self,
        ev: &Event,
        on: bool,
        k: K,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let value = ((ev.c() >> 8) & 0xff) as u8;
        let sl = *self.slots.get(si).ok_or(EmitError::BadOperand(k))?;
        let owner = sl.owner() as usize;
        let made = sl.status & (status::TOKEN | status::COPY) != 0;
        let index = if on { index_of(value) } else { None };
        if (on && (index.is_none() || made || value > 2)) || owner >= self.n {
            return Err(EmitError::BadOperand(k));
        }
        self.save_slot(si, slot_at::CMDR, 1, ev.batch)?;
        let card_at = seat_at::COMMANDER + offset_of!(SeatCmdr, cmd_card_0);
        if let Some(i) = index {
            self.save_seat(owner, card_at + 2 * i, 2, ev.batch)?;
        }
        // CR 903.4: the commander's identity (`c` bits 16 to 20) joins the
        // owner's; an `Undesignate` leaves it (written at setup only, 903.6).
        let ident = if on { ((ev.c() >> 16) & 0x1f) as u8 } else { 0 };
        if ident != 0 {
            self.save_seat(owner, IDENTITY_AT, 1, ev.batch)?;
        }
        if let Some(s) = self.slots.get_mut(si) {
            s.cmdr = (s.cmdr & !3) | if on { value } else { 0 };
        }
        if let Some(i) = index {
            let card = sl.card.to_le_bytes();
            let at = offset_of!(SeatCmdr, cmd_card_0) + 2 * i;
            self.set_cmdr_byte(owner, at, card[0]);
            self.set_cmdr_byte(owner, at + 1, card[1]);
        }
        if ident != 0 {
            let old = self.seats.get(owner).map_or(0, identity);
            self.set_cmdr_byte(owner, IDENTITY, old | ident);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                seats: 1 << owner,
                ..Touched::default()
            },
        ))
    }

    /// `Designate` / `Undesignate` of [`designation::CMDR_RETURN`] on seat
    /// `s`: `mask` bit `k` sets or clears commander `k`'s pending-return bit.
    pub(super) fn commander_designate(
        &mut self,
        s: usize,
        mask: u8,
        on: bool,
        k: K,
        batch: u16,
    ) -> Result<(), EmitError> {
        if mask & !3 != 0 {
            return Err(EmitError::BadOperand(k));
        }
        // Mask bit k is `return_bit(k)` shifted down by one (bits 1 and 2).
        let bits = mask << 1;
        let old = self
            .seats
            .get(s)
            .map(flags)
            .ok_or(EmitError::BadOperand(k))?;
        self.save_seat(s, FLAGS_AT, 1, batch)?;
        let new = if on { old | bits } else { old & !bits };
        self.set_cmdr_byte(s, FLAGS, new);
        Ok(())
    }
}
