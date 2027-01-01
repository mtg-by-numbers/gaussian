//! `gx-state::zone::fold`: the borrowed store regions and the `ZoneMove` fold.
//!
//! Design: [01-store-identity-zones.md](../../../../docs/hld/01-store-identity-zones.md) "Algorithms"; split out of [`super`] (zone).

use super::{
    Cause, DREW_EMPTY, END, FREE_CELL, FREE_SLOT, MoveError, NONE, Pos, ZoneHeader, ZoneKind, bit,
    hand, header_of, insert, kind, known_after_widened, known_in_hand, library, next_incarnation,
    position, relocate, remove, repositions, set_bit, stack, status,
};
use crate::event::emit::ce_scope;
use crate::store::ObjRef;
use crate::store::d01_store_identity_zones::{CounterCell, Seat, SeatFacts, Slot};

/// Mask of the 16 locked-set bits in `locked_free[0]`.
const LOCKED_MASK: u32 = (1u32 << ce_scope::SETS) - 1;

/// The store regions a zone fold reads and writes, borrowed from one store.
pub struct Parts<'a> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a mut [Slot],
    /// The free bitmap, one bit per slot, set when the slot is free.
    pub free: &'a mut [u32],
    /// The order array; entries past the last segment are `END`.
    pub order: &'a mut [u16],
    /// The zone headers, in dense header order.
    pub zones: &'a mut [ZoneHeader],
    /// Zone number to header index for this N.
    pub index: &'a [u8; 256],
    /// The store header's next CR 613.7 timestamp.
    pub next_ts: &'a mut u32,
    /// The store header's slot high-water mark (01 "Slot high-water
    /// mark"): one past the highest slot allocated this game.
    pub slot_high: &'a mut u16,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The seat facts (`ctl_by` widens what a move makes known, CR 724.4).
    pub seat_facts: &'a [SeatFacts],
    /// The counter spill pool's cells and free mask (set when free).
    pub counter_spill: &'a mut [CounterCell],
    /// Counter spill free mask.
    pub counter_free: &'a mut [u32],
    /// The 16 locked sets, each S/32 words, flattened.
    pub locked: &'a mut [u32],
    /// The locked-set free mask (set = free): 16 sets.
    pub locked_free: &'a [u32; crate::store::mask_words(16)],
}

/// The slot as the new object after a move from `from` to `to` (D20, 01's
/// carry table). Physical fields (`card`, `face`, `owner`, `origin`, `cmdr`)
/// stay; `incarnation`, `zone`, `known` and `attach_head` are the slot's;
/// every transient field resets to its 110.5b default, except:
///
/// - the `TOKEN` and `COPY` status bits and the copiable values `base`, which
///   say what the object is (CR 111.7, 707.10a);
/// - `cast_x` and `cast_flags` from the stack to the battlefield (CR 400.7a
///   to 400.7d).
///
/// The controller resets to the owner (CR 110.2, 108.4a).
pub fn reset_transient(old: &Slot, from: ZoneKind, to: ZoneKind) -> Slot {
    let mut s = FREE_SLOT;
    s.incarnation = old.incarnation;
    s.zone = old.zone;
    s.known = old.known;
    s.card = old.card;
    // CR 400.7, 712.6a, 716.4: a new object shows its main face, except a spell
    // that resolves (712.10, 716.3b), a token or copy, whose face is what it is
    // (707.8a), and an object coming into the game (the `Create` operand).
    let spell = matches!(from, ZoneKind::Stack) && matches!(to, ZoneKind::Battlefield);
    let keep = old.status & status::CARRIED != 0 || old.zone == NONE || spell;
    s.face = if keep { old.face } else { 0 };
    s.set_owner(old.owner());
    // CR 110.2a, 608.3: a resolving permanent spell enters under its spell's
    // controller (110.2); any other move makes a new object its owner controls.
    let flip = old.zone == NONE && crate::mutant::on("created-controlled-by-another-seat");
    let kept = matches!(from, ZoneKind::Battlefield)
        && crate::mutant::on("controller-kept-off-battlefield");
    let who = if spell || kept {
        old.controller()
    } else {
        old.owner()
    };
    s.set_controller(who ^ u8::from(flip));
    s.origin = old.origin;
    // Physical commander marker (bits 0-1, D20, CR 903.3) stays; transient
    // battle protector (bits 2-5, CR 310.9, 400.7) resets on zone moves.
    s.cmdr = old.cmdr & 3;
    // The attach chain is the slot's, not the object's: an object attached
    // to the old one is still in it, its link stale (CR 704.5m; emit's attach.rs).
    s.attach_head = old.attach_head;
    // Engine point (CR 111.7): wrong, a token that leaves the battlefield is
    // an ordinary object in its new zone, so it never ceases to exist.
    let left =
        crate::mutant::on("token-left-stays-as-card") && matches!(from, ZoneKind::Battlefield);
    s.status = old.status & if left { status::COPY } else { status::CARRIED };
    if s.status != 0 {
        s.base = old.base;
    }
    // CR 123.5, 400.7m: the stickers stay on it in a public zone (the rows follow in `emit::sticker`).
    if !matches!(to, ZoneKind::Library | ZoneKind::Hand) {
        s.status |= old.status & status::STICKERED;
    }
    // Engine point (CR 400.7d): wrong, the permanent keeps none of its
    // spell's choices.
    if matches!(from, ZoneKind::Stack)
        && matches!(to, ZoneKind::Battlefield)
        && !crate::mutant::on("permanent-forgets-its-kicks")
    {
        s.cast_x = old.cast_x;
        s.cast_flags = old.cast_flags;
    }
    s
}

/// Whether a wrong engine keeps the object of a move to its own zone `tk`
/// (`same` when the move's zones are one).
fn same_zone_kept(same: bool, tk: ZoneKind) -> bool {
    // Engine point (CR 400.8): wrong, exile to exile keeps the object.
    (crate::mutant::on("exile-to-exile-same-object") && same && matches!(tk, ZoneKind::Exile))
        // Engine point (CR 400.10): wrong, the command zone to itself keeps it.
        || (crate::mutant::on("command-to-command-same-object")
            && same
            && matches!(tk, ZoneKind::Command))
}

/// [`known_in_hand`] of the card `old` that a move takes to a hand from zone `from`, out of line.
#[cold]
#[inline(never)]
fn to_hand((known, owner): (u8, u8), from: u8, n: usize, facts: &[SeatFacts]) -> u8 {
    known_in_hand(known, kind(from, n), owner, n, facts)
}

impl Parts<'_> {
    /// The store-side `ZoneMove` fold (01, "Algorithms", phase 3; 03's
    /// `ZoneMove` row): checks the arguments, then [`Parts::move_slot`].
    /// `Create` must come from `NONE` and `Cease` go to `NONE`, and only they
    /// may (03, "ZoneMove causes").
    pub fn zone_move(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
        cause: Cause,
    ) -> Result<ObjRef, MoveError> {
        if (from == NONE) != (cause == Cause::Create) || (to == NONE) != (cause == Cause::Cease) {
            return Err(MoveError::BadCause);
        }
        self.move_slot(slot, from, to, pos)
    }

    /// Moves `slot` from zone `from` to zone `to` at `pos` and makes it a new
    /// object (CR 400.7): removes it from the source segment and inserts it at
    /// the destination, bumps the incarnation, resets transient fields and
    /// keeps physical ones (D20, [`reset_transient`]), frees its counter
    /// spill cells (CR 122.2), clears its bit in every locked set (06: a new
    /// object is never a member, CR 611.2c), stamps a new timestamp (CR
    /// 613.7e) and sets `known` (CR 400.2). A move whose destination is its
    /// current zone changes no segment but still bumps the incarnation (CR
    /// 400.8 to 400.10, D5). From `NONE` the slot must be free and its
    /// physical fields already written; to `NONE` the slot is wiped and freed
    /// (CR 111.7). `Draw` and `PushSpell` fold through here too (D5).
    ///
    /// Not here: the LKI record (01's LKI story), dirty bits and generations
    /// (`derived`, written by `emit`), and the journal (03).
    pub fn move_slot(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
    ) -> Result<ObjRef, MoveError> {
        let si = slot as usize;
        let Some(cur) = self.slots.get(si) else {
            return Err(MoveError::BadSlot);
        };
        if cur.zone != from {
            return Err(MoveError::NotInZone);
        }
        let hf = header_of(self.index, from);
        let ht = header_of(self.index, to);
        if (from != NONE && hf.is_none()) || (to != NONE && ht.is_none()) {
            return Err(MoveError::BadZone);
        }
        if from == NONE && !bit(self.free, si) {
            return Err(MoveError::NotFree);
        }
        // Segments: unlink from the source, link into the destination; a
        // same-zone move repositions in an ordered zone (01 "Algorithms").
        let mut from_seg = None;
        let mut to_seg = None;
        if from != to || repositions(from, self.n) {
            if let Some(h) = hf {
                // The slot's zone byte names this segment (verify), so it is found.
                let p = position(self.order, self.zones, h, slot).ok_or(MoveError::NotInZone)?;
                from_seg = Some((h, p));
            }
            if let Some(h) = ht {
                let len = self
                    .zones
                    .get(h)
                    .map_or(0, |z| z.len as usize)
                    .saturating_sub(usize::from(from == to));
                let p = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => len,
                    Pos::FromTop(k) => (k as usize).min(len),
                };
                to_seg = Some((h, p));
            }
        }
        self.apply_move(slot, from, to, from_seg, to_seg)
    }

    /// Executes a move whose validation and segment positions `(from_seg,
    /// to_seg)` are already known (used by [`Self::move_slot`] and `emit`'s
    /// planned folds so `position()` runs once).
    pub(crate) fn apply_move(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        from_seg: Option<(usize, usize)>,
        to_seg: Option<(usize, usize)>,
    ) -> Result<ObjRef, MoveError> {
        let si = slot as usize;
        match (from_seg, to_seg) {
            (Some((hf, pf)), Some((ht, pt))) => {
                relocate(self.order, self.zones, hf, pf, ht, pt);
            }
            (Some((hf, pf)), None) => {
                remove(self.order, self.zones, hf, pf);
            }
            (None, Some((ht, pt))) => {
                insert(self.order, self.zones, ht, pt, slot);
            }
            (None, None) => {}
        }
        let Some(&old) = self.slots.get(si) else {
            return Err(MoveError::BadSlot);
        };
        self.free_counter_spill(old.spill);
        self.clear_live_locked(si);
        let (fk, tk) = (kind(from, self.n), kind(to, self.n));
        let mut s = if to == NONE {
            FREE_SLOT
        } else {
            reset_transient(&old, fk, tk)
        };
        s.incarnation = if same_zone_kept(from == to, tk) {
            old.incarnation
        } else {
            next_incarnation(old.incarnation)
        };
        s.zone = to;
        if to != NONE {
            s.timestamp = *self.next_ts;
            // Engine point (CR 613.7d): a permanent that enters the battlefield
            // is stamped backwards, so a later entrant is the older one.
            if to == super::battlefield(self.n)
                && crate::mutant::on("battlefield-entry-stamp-reversed")
            {
                s.timestamp = !s.timestamp;
            }
            *self.next_ts = self.next_ts.wrapping_add(1);
            s.known = if matches!(tk, ZoneKind::Hand) {
                to_hand((old.known, old.owner()), from, self.n, self.seat_facts)
            } else {
                known_after_widened(tk, old.owner(), self.n, self.seat_facts)
            };
        }
        if let Some(d) = self.slots.get_mut(si) {
            *d = s;
        }
        set_bit(self.free, si, to == NONE);
        // The allocation fold keeps the high-water mark (01 "Slot
        // high-water mark"): a slot leaving `NONE` at or past it raises it.
        if from == NONE && to != NONE && slot >= *self.slot_high {
            *self.slot_high = slot.saturating_add(1);
        }
        Ok(ObjRef {
            slot,
            incarnation: s.incarnation,
        })
    }

    /// Clears slot `si`'s bit in every live locked set, skipping the scan
    /// altogether when all 16 sets are free.
    #[inline]
    fn clear_live_locked(&mut self, si: usize) {
        let [free0, ..] = *self.locked_free;
        let mut live = !free0 & LOCKED_MASK;
        if live == 0 {
            return;
        }
        let words = self.locked.len() / ce_scope::SETS as usize;
        if words == 0 {
            return;
        }
        while live != 0 {
            let s = live.trailing_zeros() as usize;
            live &= live - 1;
            if let Some(set) = self.locked.get_mut(s * words..(s + 1) * words) {
                set_bit(set, si, false);
            }
        }
    }

    /// Frees a chain of counter spill cells starting at `cell` (CR 122.2).
    fn free_counter_spill(&mut self, mut cell: u16) {
        let mut steps = 0;
        while cell != END && steps < self.counter_spill.len() {
            let Some(c) = self.counter_spill.get_mut(cell as usize) else {
                break;
            };
            let next = c.next;
            *c = FREE_CELL;
            set_bit(self.counter_free, cell as usize, true);
            cell = next;
            steps += 1;
        }
    }

    /// The `Draw` fold (03's `Draw` row): the top card of `seat`'s library
    /// goes to the bottom of its hand as a new object (CR 121.1, 400.7). From
    /// an empty library nothing moves and the seat's drew-from-empty flag is
    /// set (CR 704.5b); the result is then `None`.
    pub fn draw(&mut self, seat: usize) -> Result<Option<ObjRef>, MoveError> {
        if seat >= self.n || seat >= self.seats.len() {
            return Err(MoveError::BadSeat);
        }
        let lib = library(seat);
        let held = super::cards(
            self.order,
            self.zones,
            self.index,
            self.slots,
            (lib, self.n),
        );
        let top = super::drawn(held, 0);
        match top {
            None => {
                // Engine point (CR 121.4): wrong, a draw from an empty library
                // leaves no mark.
                if let Some(s) = self.seats.get_mut(seat)
                    && !crate::mutant::on("empty-draw-forgotten")
                {
                    s.flags |= DREW_EMPTY;
                }
                Ok(None)
            }
            Some(slot) => self.move_slot(slot, lib, hand(seat), Pos::Bottom).map(Some),
        }
    }

    /// The `PushSpell` fold (03's `PushSpell` row): `slot` goes from its zone
    /// to the top of the stack as a new object (CR 601.2a, 400.7).
    pub fn push_spell(&mut self, slot: u16) -> Result<ObjRef, MoveError> {
        let from = self
            .slots
            .get(slot as usize)
            .ok_or(MoveError::BadSlot)?
            .zone;
        self.move_slot(slot, from, stack(self.n), Pos::Top)
    }
}
