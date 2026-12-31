//! The facts word and seat facts folds (D-ARCH1): `Designate` / `Undesignate`
//! of a registered designation, the zone move's carry, and rollback.
//!
//! Design: [01-store-identity-zones.md](../../../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"). The registry is [`crate::facts`].

use super::*;
use crate::facts::{self as reg, At, CARRY_MASK};
use crate::journal::region::{FACTS, SEAT_FACTS};

impl<B: MarkOps> Regions<'_, B> {
    /// Journals the facts word of slot `si` (8 bytes, offset 0).
    pub(super) fn save_facts(&mut self, si: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = self.facts.get(si).copied().unwrap_or(0);
        self.save::<{ FACTS }>(si as u16, 0, &w.to_le_bytes(), ev)
    }

    /// The save half of a copy's facts carry (CR 707.10, D-ARCH1): the word
    /// the copy takes from stack object `src`, [`reg::copied`] (the alternative
    /// cost id, the option flags, the referenced seat: the choices made
    /// casting it; and the defending player it names), with the copy slot's own word journalled first. `None`
    /// when the copy would take the zero word, nearly every copy.
    pub(super) fn facts_copy_save(
        &mut self,
        si: usize,
        src: usize,
        ev: u16,
    ) -> Result<Option<u64>, EmitError> {
        let w = self.facts.get(src).copied().unwrap_or(0);
        self.facts_copy_word_save(si, w, ev)
    }

    /// [`Self::facts_copy_save`] for a departed original, whose facts word
    /// its LKI row holds (`w`, CR 608.2h).
    pub(super) fn facts_copy_word_save(
        &mut self,
        si: usize,
        w: u64,
        ev: u16,
    ) -> Result<Option<u64>, EmitError> {
        let w = reg::copied(w);
        if w == 0 {
            return Ok(None);
        }
        self.save_facts(si, ev)?;
        Ok(Some(w))
    }

    /// The write half of [`Self::facts_copy_save`]. It cannot fail.
    #[inline]
    pub(super) fn facts_copy_put(&mut self, si: usize, w: Option<u64>) {
        if let (Some(w), Some(slot)) = (w, self.facts.get_mut(si)) {
            *slot = w;
        }
    }

    /// `Designate` / `Undesignate` of a registered object designation on
    /// object `a` (`SEAT_NONE`): sets or clears a flag, or writes or zeroes a
    /// value field, in the object's facts word. The object must be in the
    /// entry's zone; a value must be 1 to the field's range (a seat field: to N).
    pub(super) fn facts_mark(
        &mut self,
        ev: &Event,
        on: bool,
        k: K,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let e = reg::object_entry((ev.c() & 0xff) as u8).ok_or(EmitError::BadOperand(k))?;
        let si = self.live(ev.a)?;
        let z = self.slots.get(si).map_or(zone::NONE, |s| s.zone);
        let (stack, bf) = (zone::stack(self.n), zone::battlefield(self.n));
        let placed = match e.at {
            At::Stack => z == stack,
            At::Battlefield => z == bf,
            At::StackOrBattlefield => z == stack || z == bf,
            At::Graveyard => zone::kind(z, self.n) == zone::ZoneKind::Graveyard,
        };
        let value = u64::from((ev.c() >> 8) & 0xffff);
        if !placed || (e.value && on && (value == 0 || value > e.max_value(self.n))) {
            return Err(EmitError::BadOperand(k));
        }
        let old = self
            .facts
            .get(si)
            .copied()
            .ok_or(EmitError::BadOperand(k))?;
        let set = if e.value { value } else { 1 };
        let new = reg::put(old, e.field, if on { set } else { 0 });
        self.save_facts(si, ev.batch)?;
        if let Some(w) = self.facts.get_mut(si) {
            *w = new;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `Designate` / `Undesignate` of a registered seat fact on seat `s`:
    /// writes the value (little-endian, in the field's bytes) or zero.
    pub(super) fn seat_fact(
        &mut self,
        s: usize,
        ev: &Event,
        on: bool,
        k: K,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let e = reg::seat_entry((ev.c() & 0xff) as u8).ok_or(EmitError::BadOperand(k))?;
        let value = (ev.c() >> 8) & 0xffff;
        let (off, len) = (usize::from(e.offset), usize::from(e.bytes));
        if on && len < 4 && u64::from(value) >> (8 * len) != 0 {
            return Err(EmitError::BadOperand(k));
        }
        let rec = self.seat_facts.get(s).ok_or(EmitError::BadOperand(k))?;
        let mut img = reg::seat_facts_to_bytes(rec);
        let v = if on { value } else { 0 }.to_le_bytes();
        let (Some(at), Some(new)) = (img.get_mut(off..off + len), v.get(..len)) else {
            return Err(EmitError::BadOperand(k));
        };
        if self.mb.is_open() {
            self.save::<{ FACTS }>(SEAT_FACTS | s as u16, off, at, ev.batch)?;
        }
        at.copy_from_slice(new);
        if let Some(rec) = self.seat_facts.get_mut(s) {
            *rec = reg::seat_facts_from_bytes(&img);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    /// The save half of a zone move's facts carry (CR 400.7): the word the
    /// object has after the move, when that is not the word it has now, with
    /// the old word journalled. A resolving permanent spell keeps bits 0 to
    /// 27; every other move clears the word. The zero word, nearly every
    /// move's, is one load and one compare here; the rest is out of line.
    #[inline(always)]
    pub(super) fn facts_move_save(
        &mut self,
        si: usize,
        ft: (u8, u8),
        ev_c: u32,
        ev: u16,
    ) -> Result<Option<u64>, EmitError> {
        // CR 403.4: an entry once a turn is under way sets `ENTERED_THIS_TURN`.
        let bf = zone::battlefield(self.n);
        let entered = ft.1 == bf && ft.0 != bf && self.turn_plan.turn_no != 0;
        let enter = u64::from(entered) << reg::ENTERED_THIS_TURN.shift;
        match self.facts.get(si) {
            Some(&old) if old | enter != 0 => {
                let other = ft.0 == zone::stack(self.n)
                    && ft.1 == bf
                    && zone::under(ev_c).is_some_and(|seat| {
                        usize::from(seat) < self.n
                            && self.slots.get(si).is_some_and(|s| s.controller() != seat)
                    });
                self.facts_move_cold(si, old, ft, enter, other, ev)
            }
            _ => Ok(None),
        }
    }

    #[cold]
    #[inline(never)]
    fn facts_move_cold(
        &mut self,
        si: usize,
        old: u64,
        (from, to): (u8, u8),
        enter: u64,
        cast_by_other: bool,
        ev: u16,
    ) -> Result<Option<u64>, EmitError> {
        let carries = from == zone::stack(self.n) && to == zone::battlefield(self.n);
        let door = if carries { self.door_entering(si) } else { 0 };
        // Engine point (CR 702.174b): the gift's promise stays with the spell
        // and is not carried onto the permanent it becomes.
        let keep = if crate::mutant::on("gift-not-carried") {
            CARRY_MASK & !reg::GIFT.mask()
        } else {
            CARRY_MASK
        };
        // CR 400.7, 608.3: what happens to the spell is not said of the permanent it becomes.
        let keep = keep & !reg::INTO_EXILE.mask();
        // Engine point (CR 601.2a, 603.4): wrong, a spell cast by another player reads as cast by its controller.
        let other = if carries
            && old & reg::ZONE.mask() != 0
            && cast_by_other
            && !crate::mutant::on("cast-by-other-ignored")
        {
            reg::CAST_BY_OTHER.mask()
        } else {
            0
        };
        let new =
            (if carries { old & keep } else { 0 }) | enter | door | other | monstrous_kept(old);
        if new == old {
            return Ok(None);
        }
        self.save_facts(si, ev)?;
        Ok(Some(new))
    }

    /// CR 709.5d: the door bit of a Room spell whose half was cast, which
    /// enters with that door unlocked (face 1 the left half, face 2 the
    /// right); `0` for anything else.
    #[cold]
    fn door_entering(&self, si: usize) -> u64 {
        let Some(s) = self.slots.get(si) else {
            return 0;
        };
        if s.cast_as != crate::event::emit::faces::cast_as::HALF
            || crate::mutant::on("cast-half-enters-locked")
            // Engine point (CR 709.5d, 707.10): a copy of the spell loses the half.
            || (s.status & crate::zone::status::COPY != 0
                && crate::mutant::on("room-spell-copy-enters-locked"))
        {
            return 0;
        }
        match s.face {
            1 => reg::DOOR_0.mask(),
            2 => reg::DOOR_1.mask(),
            _ => 0,
        }
    }

    /// The write half, after the move. It cannot fail.
    #[inline]
    pub(super) fn facts_move_put(&mut self, si: usize, new: Option<u64>) {
        if let (Some(w), Some(slot)) = (new, self.facts.get_mut(si)) {
            *slot = w;
        }
    }
}

/// Rollback of one `FACTS` record (marks' restore): a slot's facts word, or
/// bytes of a seat's facts record. Sets `DESIGNATION` dirty on the slot or seat
/// (`SEAT_COUNTERS` for a kind of counter).
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target & SEAT_FACTS != 0 {
        let s = usize::from(target & !SEAT_FACTS);
        let Some(rec) = r.seat_facts.get_mut(s) else {
            return false;
        };
        let mut img = reg::seat_facts_to_bytes(rec);
        let Some(dst) = img.get_mut(off..off + p.len()) else {
            return false;
        };
        dst.copy_from_slice(p);
        *rec = reg::seat_facts_from_bytes(&img);
        // Some facts are counters (CR 122.1).
        let at = |id| reg::seat_entry(id).is_some_and(|e| usize::from(e.offset) == off);
        let counted = at(reg::id::EXPERIENCE) || at(reg::id::TICKETS);
        d.set_dirty_seat(
            s,
            if counted {
                facet::SEAT_COUNTERS
            } else {
                facet::DESIGNATION
            },
        );
        return true;
    }
    let t = usize::from(target);
    match (r.facts.get_mut(t), <[u8; 8]>::try_from(p)) {
        (Some(w), Ok(b)) if off == 0 => {
            *w = u64::from_le_bytes(b);
            d.set_dirty_slot(t, facet::DESIGNATION);
            true
        }
        _ => false,
    }
}

/// Engine point (CR 701.37b): wrong, the monstrous designation stays with a
/// card that leaves the battlefield, so it is monstrous when it comes back.
fn monstrous_kept(old: u64) -> u64 {
    if crate::mutant::on("monstrous-survives-leaving") {
        old & reg::MONSTROUS.mask()
    } else {
        0
    }
}
