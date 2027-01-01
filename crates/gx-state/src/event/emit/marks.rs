//! Undo marks: open, close, keep and rollback (03 "Undo marks", D6, CR 734.1).

use super::*;
use crate::store::d07_replacement::Shield;

mod guard;
mod rows;
pub use guard::{Guard, commit_guard, guard, undo_guard};
pub use rows::{close_mark_logged, open_mark_logged};

// ---------------------------------------------------------------- marks

/// The mark state of a control header (04): `top`, `used`, `depth`, flags and the decision record.
pub fn mark_state(c: &Control) -> MarkState {
    let (f, n) = (c.frame.to_le_bytes(), c.count.to_le_bytes());
    MarkState {
        top: c.top,
        used: c.used,
        depth: c.depth,
        cflags: c.flags,
        decision: [
            c.seat, c.answerer, c.dkind, c.dflags, f[0], f[1], n[0], n[1],
        ],
    }
}

/// Restores the control header and decision record from the mark; whether a
/// byte of them changed. One compare of the packed state, then the writes
/// only when it differs: a trial that wrote no frame pays the compare alone.
#[inline(always)]
fn restore_control(c: &mut Control, m: &MarkState) -> bool {
    if mark_state(c) == *m {
        return false;
    }
    let d = m.decision;
    c.top = m.top;
    c.used = m.used;
    c.depth = m.depth;
    c.flags = m.cflags;
    c.seat = d[0];
    c.answerer = d[1];
    c.dkind = d[2];
    c.dflags = d[3];
    c.frame = u16::from_le_bytes([d[4], d[5]]);
    c.count = u16::from_le_bytes([d[6], d[7]]);
    true
}

/// The `CONTROL` bit when [`restore_control`] changed the header: a rollback
/// that leaves it as it found it (a trial that wrote no frame) keeps the
/// facet's generation, which is a posed decision's tag (#5564).
const fn control_bit(changed: bool) -> u64 {
    if changed { facet::CONTROL } else { 0 }
}

/// Opens an undo mark (CR 601.2a, 602.2a; 03 "Undo marks"): saves the
/// control header and decision record and, under `Full`, the log's
/// [`FullMark`](journal::FullMark) as the mark's first record. Under `Undo`,
/// marks a caller mark opened over an existing mark so game-frame closes of
/// older marks defer until this mark rolls back.
pub fn open_mark<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &L,
) -> Result<MarkHandle, CapacityExceeded> {
    open_mark_with::<J, L, G, true>(g, log)
}

/// Store half of [`open_mark`] without setting the caller-over-mark flag:
/// used by game frames ([`open_mark_logged`]).
pub(super) fn open_mark_inner<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &L,
) -> Result<MarkHandle, CapacityExceeded> {
    open_mark_with::<J, L, G, false>(g, log)
}

#[inline(always)]
fn open_mark_with<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized, const CALLER: bool>(
    g: &mut G,
    log: &L,
) -> Result<MarkHandle, CapacityExceeded> {
    let r = g.regions();
    let state = mark_state(r.control);
    let h = if CALLER && J::MODE == crate::journal::Mode::Undo {
        r.mb.open_caller(state)?
    } else {
        r.mb.open(state)?
    };
    if J::RECORDS_EVENTS
        && let Err(e) = r.mb.push_full(&log.mark())
    {
        // The mark was just opened and holds no record: closing it undoes the open.
        let _ = r.mb.close(h);
        return Err(e);
    }
    Ok(h)
}

/// Closes the newest mark (`CastCommitted`). The store half only: a game
/// path closes through [`close_mark_logged`].
pub fn close_mark<G: EmitStore + ?Sized>(g: &mut G, h: MarkHandle) -> Result<(), MarkError> {
    g.regions().mb.close(h)
}

/// Pushes a keep record: final events rollback re-emits (CR 734.1). A kept
/// `Shuffle` must have its order staged in `payload` at its `c`, whatever its
/// source: the order is copied into the mark buffer beside the record, since
/// `Scratch` does not survive a decision (D2). Ok(false) with no mark open.
/// On an error nothing was pushed.
pub fn keep<G: EmitStore + ?Sized>(
    g: &mut G,
    events: &[Event],
    payload: &[u16],
) -> Result<bool, EmitError> {
    let r = g.regions();
    if !r.mb.is_open() {
        return Ok(false);
    }
    let head = r.mb.head();
    let ev = events.first().map_or(0, |e| e.batch);
    r.mb.push_keep(ev, events)?;
    for (i, e) in events.iter().enumerate() {
        if e.event_kind() != Some(K::Shuffle) {
            continue;
        }
        // A seat at or past `n` has no library: `library(n)` is another zone.
        let seat = e.seat() as usize;
        let lib = zone::library(seat);
        let len = zone::header_of(r.index, lib)
            .filter(|_| seat < r.n)
            .and_then(|h| r.zones.get(h))
            .map(|z| z.len as usize);
        let at = e.c() as usize;
        let Some(order) = len.and_then(|n| payload.get(at..at + n)) else {
            r.mb.truncate_to(head);
            return Err(EmitError::BadOperand(K::Shuffle));
        };
        for (c, chunk) in order.chunks(KEEP_DATA_WORDS).enumerate() {
            let off = (c * KEEP_DATA_WORDS) as u16;
            if let Err(x) = r.mb.push_keep_data(i as u16, off, chunk) {
                r.mb.truncate_to(head);
                return Err(x.into());
            }
        }
    }
    Ok(true)
}

/// Order words per keep-data record (248 bytes of prior-byte room).
const KEEP_DATA_WORDS: usize = 124;

/// Words of kept shuffle orders rollback can hold: two whole libraries at
/// the longest shuffle (`rng::MAX_SHUFFLE`), 4 KB on the stack. It no longer
/// follows the mark buffer's size, which grew to 44,672 B (01), so a rollback
/// does not clear 44 KB of stack; more kept order words is `KeepOut`.
const KEPT_WORDS: usize = 2 * crate::rng::MAX_SHUFFLE;

/// The facets a slot restore of bytes `off..off + len` sets dirty:
/// each restored byte's own facet from the slot byte table, except the
/// status word, whose bits each own a different facet: there only the
/// facets of the bits the restore flipped (`was` to `now`). A rolled-back
/// tap then sets `TAPPED` dirty, not every status facet with `CHARS_BASE`,
/// so a rollback no longer forces a full `ce` and `chars` refresh.
#[inline(always)]
fn slot_restore_facets(off: usize, len: usize, was: u16, now: u16) -> FacetSet {
    let (st, st_end, end) = (slot_at::STATUS, slot_at::STATUS + 2, off + len);
    if off == st && len == 2 {
        return verify::status_facets(was, now);
    }
    let below = if off < st {
        verify::slot_range_facets(off, end.min(st) - off)
    } else {
        0
    };
    let above = if end > st_end {
        let from = off.max(st_end);
        verify::slot_range_facets(from, end - from)
    } else {
        0
    };
    let status = if off < st_end && end > st {
        verify::status_facets(was, now)
    } else {
        0
    };
    below | above | status
}

/// Writes prior bytes back into the store and sets dirty what it restored.
struct Restore<'r, 'a, 'd, B> {
    r: &'r mut Regions<'a, B>,
    d: &'r mut DerivedRegions<'d>,
    piles: &'r mut super::pile::PilePool<'a>,
    facets: FacetSet,
    /// End of the highest frame bytes restored.
    frames_hi: usize,
}

impl<B> Restore<'_, '_, '_, B> {
    /// A shield restore: one row's `remaining`, or a whole freed row.
    fn shield(&mut self, target: u16, off: usize, p: &[u8]) -> bool {
        let ok = if target == pool::SHIELD_ROW {
            let k = off / Shield::SIZE;
            match (self.r.shields.get_mut(k), super::shields::row_from_bytes(p)) {
                (Some(sh), Some(v)) if off.is_multiple_of(Shield::SIZE) => {
                    *sh = v;
                    true
                }
                _ => false,
            }
        } else {
            match (self.r.shields.get_mut(off / 2), p) {
                (Some(sh), &[lo, hi]) if off.is_multiple_of(2) => {
                    sh.remaining = u16::from_le_bytes([lo, hi]);
                    true
                }
                _ => false,
            }
        };
        if ok {
            self.facets |= facet::SHIELDS;
        }
        ok
    }

    /// A slot record restore: the bytes back at `off`, and what they dirty.
    #[inline(always)]
    fn slot(&mut self, t: usize, off: usize, p: &[u8]) -> bool {
        let Some(sl) = self.r.slots.get_mut(t) else {
            return false;
        };
        if off + p.len() > SLOT_BYTES {
            return false;
        }
        let (was, linked) = (sl.status, sl.attached);
        if !save::slot_write_field(sl, off, p) {
            let mut b = bytes::slot_to_bytes(sl);
            let Some(dst) = b.get_mut(off..off + p.len()) else {
                return false;
            };
            dst.copy_from_slice(p);
            *sl = bytes::slot_from_bytes(&b);
        }
        let (now_status, now_attached) = (sl.status, sl.attached);
        let f = slot_restore_facets(off, p.len(), was, now_status);
        self.d.set_dirty_slot(t, f);
        self.facets |= f;
        // A restored `attached` link moves the slot between hosts:
        // they go dirty as `emit` set them (`hosts_moved`, W6-1).
        if off < slot_at::ATTACHED + 4 && off + p.len() > slot_at::ATTACHED {
            for h in super::attach::hosts_moved(linked, now_attached)
                .into_iter()
                .flatten()
            {
                self.d.set_dirty_slot(usize::from(h), facet::ATTACH);
            }
        }
        true
    }

    /// A seat record restore.
    #[inline(always)]
    fn seat(&mut self, t: usize, off: usize, p: &[u8]) -> bool {
        let Some(sl) = self.r.seats.get_mut(t) else {
            return false;
        };
        if off + p.len() > bytes::SEAT_BYTES {
            return false;
        }
        if !save::seat_write_field(sl, off, p) {
            let mut b = bytes::seat_to_bytes(sl);
            let Some(dst) = b.get_mut(off..off + p.len()) else {
                return false;
            };
            dst.copy_from_slice(p);
            *sl = bytes::seat_from_bytes(&b);
        }
        let f = verify::seat_range_facets(off, p.len());
        self.d.set_dirty_seat(t, f);
        self.facets |= f;
        true
    }

    fn order(&mut self, slot: u16, p: &[u8]) -> bool {
        let &[flags, hf, pf0, pf1, ht, _, pt0, pt1] = p else {
            return false;
        };
        let (hf, pf, ht, pt) = (
            hf as usize,
            u16::from_le_bytes([pf0, pf1]) as usize,
            ht as usize,
            u16::from_le_bytes([pt0, pt1]) as usize,
        );
        let r = &mut *self.r;
        let inserted = flags & ORDER_INSERTED != 0;
        let removed = flags & ORDER_REMOVED != 0;
        if inserted && removed {
            let Some(zh) = r.zones.get(ht) else {
                return false;
            };
            if pt >= zh.len as usize
                || r.order.get(zh.start as usize + pt) != Some(&slot)
                || hf >= r.zones.len()
                || zone::used(r.zones) > r.order.len()
            {
                return false;
            }
            if zone::relocate(r.order, r.zones, ht, pt, hf, pf) == zone::END {
                return false;
            }
        } else {
            if inserted {
                let Some(zh) = r.zones.get(ht) else {
                    return false;
                };
                if pt >= zh.len as usize || r.order.get(zh.start as usize + pt) != Some(&slot) {
                    return false;
                }
                zone::remove(r.order, r.zones, ht, pt);
            }
            if removed {
                if hf >= r.zones.len() || zone::used(r.zones) >= r.order.len() {
                    return false;
                }
                zone::insert(r.order, r.zones, hf, pf, slot);
            }
        }
        self.facets |= facet::ORDER;
        self.d.set_dirty_slot(slot as usize, facet::ORDER);
        true
    }

    fn word(&mut self, pool_id: u16, off: usize, p: &[u8]) -> bool {
        if pool_id >= pool::LINKS {
            if let pool::LINKS | pool::LINKS_FREE = pool_id {
                return super::link::restore(self.r, self.d, &mut self.facets, pool_id, off, p);
            }
            if let pool::STICKERS | pool::STICKERS_FREE = pool_id {
                return super::sticker::restore(
                    self.r,
                    self.d,
                    &mut self.facets,
                    (pool_id, off),
                    p,
                );
            }
            if let pool::PATCHES | pool::PATCHES_FREE = pool_id {
                return super::patch::restore(self.r, &mut self.facets, pool_id, off, p);
            }
            if let pool::PILES | pool::PILES_FREE = pool_id {
                return super::pile::restore(self.piles, &mut self.facets, (pool_id, off), p);
            }
        }
        let &[b0, b1, b2, b3] = p else {
            return false;
        };
        if !off.is_multiple_of(4) {
            return false;
        }
        let v = u32::from_le_bytes([b0, b1, b2, b3]);
        let per_set = self.r.locked.len() / ce_scope::SETS as usize;
        let (words, f) = match pool_id {
            pool::FREE => (&mut *self.r.free, facet::ZONE),
            pool::COUNTER_FREE => (&mut *self.r.counter_free, facet::COUNTERS),
            pool::LOCKED => {
                // A locked set moves back (derived.rs `CE_RECORDS`).
                self.d.bump_ce_records();
                (&mut *self.r.locked, facet::CE)
            }
            pool::SHIELD_FREE => (&mut *self.r.shields_free, facet::SHIELDS),
            pool::TARGETS_FREE => (&mut *self.r.targets_free, facet::STACK),
            pool::CHOICES => (&mut *self.r.choices, facet::STACK),
            pool::CHOICES_FREE => (&mut *self.r.choices_free, facet::STACK),
            pool::TARGETS => {
                let Some(t) = self.r.targets.get_mut(off / 4) else {
                    return false;
                };
                *t = ObjRef::from_u32(v);
                self.facets |= facet::STACK;
                return true;
            }
            _ => return false,
        };
        let changed = match words.get_mut(off / 4) {
            Some(w) => core::mem::replace(w, v) ^ v,
            None => return false,
        };
        // Set dirty the slots whose bit the restore flipped (gx-view pulls per slot).
        let first = match pool_id {
            pool::FREE => Some(32 * (off / 4)),
            pool::LOCKED if per_set > 0 => Some(32 * ((off / 4) % per_set)),
            _ => None,
        };
        if let Some(first) = first {
            let mut m = changed;
            while m != 0 {
                self.d
                    .set_dirty_slot(first + m.trailing_zeros() as usize, f);
                m &= m - 1;
            }
        }
        self.facets |= f;
        true
    }
}

impl<B> UndoTarget for Restore<'_, '_, '_, B> {
    #[inline]
    fn restore(&mut self, rec: &UndoRec, p: &[u8]) -> bool {
        let (t, off) = (rec.target as usize, rec.offset as usize);
        match rec.region {
            region::CONTROL => self.control(rec.target, off, p),
            region::SLOT => self.slot(t, off, p),
            region::HEADER => self.header(off, p),
            region::SEAT => self.seat(t, off, p),
            region::ORDER => self.order(rec.target, p),
            region::POOLS => match rec.target {
                pool::COUNTER_CELLS => {
                    let c = off / CELL_BYTES;
                    if !off.is_multiple_of(CELL_BYTES) || p.len() != CELL_BYTES {
                        return false;
                    }
                    let Some(at) = self.r.counter_spill.get_mut(c) else {
                        return false;
                    };
                    let mut b = [0u8; CELL_BYTES];
                    b.copy_from_slice(p);
                    let cell = bytes::cell_from_bytes(&b);
                    let owner = at.slot;
                    *at = cell;
                    self.d.set_dirty_slot(owner as usize, facet::COUNTERS);
                    self.d.set_dirty_slot(cell.slot as usize, facet::COUNTERS);
                    self.facets |= facet::COUNTERS;
                    true
                }
                pool::CMD_DAMAGE => {
                    let v = off / (2 * self.r.n.max(1));
                    match (self.r.cmd_damage.get_mut(off), p) {
                        (Some(cell), &[b]) => *cell = b,
                        _ => return false,
                    }
                    self.d.set_dirty_seat(v, facet::CMDR_DAMAGE);
                    self.facets |= facet::CMDR_DAMAGE;
                    true
                }
                pool::SHIELD_REMAINING | pool::SHIELD_ROW => self.shield(rec.target, off, p),
                id => self.word(id, off, p),
            },
            region::HISTORY => {
                let id = off / 2;
                let &[lo, hi] = p else {
                    return false;
                };
                if !off.is_multiple_of(2) {
                    return false;
                }
                let Some(cell) = self.r.history.get_mut(t).and_then(|h| h.get_mut(id)) else {
                    return false;
                };
                *cell = u16::from_le_bytes([lo, hi]);
                let f = tally::facet_of(id);
                self.d.set_dirty_seat(t, f);
                self.facets |= f;
                true
            }
            region::COMBAT => {
                self.facets |= facet::COMBAT;
                super::combat::restore(self.r, self.d, rec.target, off, p)
            }
            region::FACTS => {
                self.facets |= facet::DESIGNATION;
                super::facts::restore(self.r, self.d, rec.target, off, p)
            }
            reg => self.records(reg, rec.target, off, p),
        }
    }
}

impl<B> Restore<'_, '_, '_, B> {
    /// The record regions: `ce` records (06) and the trigger records,
    /// pending area, delayed records and LKI rows (08, D17).
    #[cold]
    #[inline(never)]
    fn records(&mut self, reg: u8, target: u16, off: usize, p: &[u8]) -> bool {
        match reg {
            region::CE => {
                self.facets |= facet::CE;
                super::ce::restore(self.r, self.d, target, off, p)
            }
            region::PENDING | region::LKI => {
                self.facets |= facet::PENDING | facet::DELAYED | facet::LKI;
                super::triggers::restore(self.r, reg, target, off, p)
            }
            _ => false,
        }
    }
}

/// One past the highest header byte [`Restore::header_seats`] reads: a
/// header record that starts at or past it restores no seat field (#354).
const SEAT_FIELD_END: usize = 8;
const _: () = assert!(
    header_at::N_SEATS < SEAT_FIELD_END
        && header_at::STARTING < SEAT_FIELD_END
        && header_at::FORMAT < SEAT_FIELD_END
        && header_at::FLAGS < SEAT_FIELD_END
        && header_at::LEFT < SEAT_FIELD_END
        && 3 < SEAT_FIELD_END
);

/// Copies a restored frame slice `p` into `dst` (same length), handling the
/// hot 1, 2, 4, and 8-byte `FrameSet`/`ChoiceMade` restores without calling
/// `memcpy`.
#[inline(always)]
fn copy_frame_restore(dst: &mut [u8], p: &[u8]) {
    match (dst, p) {
        ([a], &[x]) => *a = x,
        ([a, b], &[x, y]) => [*a, *b] = [x, y],
        ([a, b, c, d], &[x0, x1, x2, x3]) => [*a, *b, *c, *d] = [x0, x1, x2, x3],
        ([a, b, c, d, e, f, g, h], &[x0, x1, x2, x3, x4, x5, x6, x7]) => {
            [*a, *b, *c, *d, *e, *f, *g, *h] = [x0, x1, x2, x3, x4, x5, x6, x7];
        }
        (dst, p) => dst.copy_from_slice(p),
    }
}

/// Entries into [`Restore::header_seats`], counted for the unit test only.
#[cfg(test)]
static HEADER_SEATS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(test)]
#[path = "marks_header_tests.rs"]
mod header_tests;

impl<B> Restore<'_, '_, '_, B> {
    /// A header record: `p` back at byte `off` (a range past the end is
    /// refused). Past every byte [`Self::header_seats`] reads (the rng,
    /// `next_ts`, `batch_next`, `slot_high`, the `ce` counters and the damage
    /// mask) it keeps no image and no seat diff: a whole field is written
    /// alone, any other range through the image (#354). A seat field takes the
    /// whole image and the seats it dirties (#392).
    #[inline(always)]
    fn header(&mut self, off: usize, p: &[u8]) -> bool {
        if off + p.len() > header_at::END {
            return false;
        }
        if off >= SEAT_FIELD_END {
            self.r.header_write(off, p);
        } else if off == 3
            && let &[b] = p
        {
            #[cfg(test)]
            HEADER_SEATS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            let was = self.r.header.seat_fields[3];
            self.r.header.seat_fields[3] = b;
            if was != b {
                let n = self.r.n;
                if usize::from(was) < n {
                    self.d
                        .set_dirty_seat(usize::from(was), facet::TURN | facet::CONTROL);
                }
                if usize::from(b) < n {
                    self.d
                        .set_dirty_seat(usize::from(b), facet::TURN | facet::CONTROL);
                }
            }
            self.facets |= facet::TURN | facet::CONTROL;
            return true;
        } else if off + p.len() <= SEAT_FIELD_END {
            let old = self.r.header.seat_fields;
            let Some(dst) = self.r.header.seat_fields.get_mut(off..off + p.len()) else {
                return false;
            };
            dst.copy_from_slice(p);
            let new = self.r.header.seat_fields;
            self.header_seats(&old, &new);
        } else {
            let old = self.r.header_image();
            let mut b = old;
            let Some(dst) = b.get_mut(off..off + p.len()) else {
                return false;
            };
            dst.copy_from_slice(p);
            self.r.set_header_image(&b);
            self.header_seats(&old, &b);
        }
        self.facets |= verify::header_range_facets(off, p.len());
        true
    }

    /// Seat dirty bits for restored header seat fields: the game
    /// fields' seats get `GameSetup`'s write-set, as its `emit` set them; the left mask's changed
    /// seats get `SEAT_STATUS`; the old and new active and priority seats get
    /// `TURN | CONTROL`.
    fn header_seats(&mut self, old: &[u8], new: &[u8]) {
        #[cfg(test)]
        HEADER_SEATS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        let n = self.r.n;
        // The game fields `GameSetup` writes: the seats it set dirty, under
        // either seat count (`setup_seats`).
        let byte = |b: &[u8], i: usize| b.get(i).copied().unwrap_or(0);
        let game = [header_at::N_SEATS, header_at::STARTING, header_at::FORMAT]
            .iter()
            .any(|&i| byte(old, i) != byte(new, i))
            || (byte(old, header_at::FLAGS) ^ byte(new, header_at::FLAGS)) & verify::AUTOPAY != 0;
        if game {
            let f = WRITES
                .get(K::GameSetup as usize)
                .copied()
                .unwrap_or_default();
            let (a, b) = (byte(old, header_at::N_SEATS), byte(new, header_at::N_SEATS));
            let mut m = super::seats::setup_seats(a, n) | super::seats::setup_seats(b, n);
            while m != 0 {
                self.d.set_dirty_seat(m.trailing_zeros() as usize, f);
                m &= m - 1;
            }
        }
        let mut left =
            (byte(old, header_at::LEFT) ^ byte(new, header_at::LEFT)) as u32 & ((1 << n) - 1);
        while left != 0 {
            self.d
                .set_dirty_seat(left.trailing_zeros() as usize, facet::SEAT_STATUS);
            left &= left - 1;
        }
        for i in [2, 3] {
            let (was, now) = (byte(old, i), byte(new, i));
            if was != now {
                for s in [was, now] {
                    if (s as usize) < n {
                        self.d
                            .set_dirty_seat(s as usize, facet::TURN | facet::CONTROL);
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn control(&mut self, target: u16, off: usize, p: &[u8]) -> bool {
        use super::control::{PLAN_STEP_AT, plan_from_bytes, plan_to_bytes, target as t};
        match target {
            t::TURN_PLAN => {
                if off == PLAN_STEP_AT
                    && let &[cursor, bits_n_ins, step_no] = p
                {
                    let tp = &mut *self.r.turn_plan;
                    tp.cursor = cursor;
                    tp.bits_n_ins = bits_n_ins;
                    tp.step_no = step_no;
                    self.facets |= facet::TURN_PLAN;
                    return true;
                }
                if off + p.len() > TurnPlan::SIZE {
                    return false;
                }
                let mut b = plan_to_bytes(self.r.turn_plan);
                let Some(dst) = b.get_mut(off..off + p.len()) else {
                    return false;
                };
                dst.copy_from_slice(p);
                *self.r.turn_plan = plan_from_bytes(&b);
                self.facets |= facet::TURN_PLAN;
                true
            }
            t::FRAMES => match self.r.frames.get_mut(off..off + p.len()) {
                Some(dst) => {
                    copy_frame_restore(dst, p);
                    self.frames_hi = self.frames_hi.max(off + p.len());
                    self.facets |= facet::CONTROL;
                    true
                }
                None => false,
            },
            _ => false,
        }
    }
}

/// Rolls back to mark `h` (CR 734.1; 03 "Undo marks", D6): restores every
/// store field written since the mark, newest first; sets dirty the facets it
/// restored and bumps their generations (D11: never down; `derived` is never
/// journalled); restores the control header and decision record from the
/// mark; under `Full`, truncates the log to the mark's `FullMark`; then
/// re-emits the keep records in order (copied to the front of `keeps` for the
/// caller's after-write probe). Returns the number of keep events.
pub fn rollback<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    h: MarkHandle,
    keeps: &mut [Event],
    _payload: &[u16],
) -> Result<usize, EmitError> {
    // Kept shuffle orders are rare: the 5 KB word buffer is zeroed only when
    // the mark holds one (`rollback_words`), not on every rollback.
    if let Some(n) = rollback_words::<J, L, G>(g, d, log, h, keeps, &mut [])? {
        return Ok(n);
    }
    let mut words = [0u16; KEPT_WORDS];
    rollback_words::<J, L, G>(g, d, log, h, keeps, &mut words)?
        .ok_or(EmitError::Mark(MarkError::NoMark))
}

/// [`rollback`] with `words` for the kept shuffle orders: `Ok(None)`, with
/// nothing changed, when `words` is too short for them (the mark buffer
/// checks that before it restores any byte).
fn rollback_words<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    h: MarkHandle,
    keeps: &mut [Event],
    words: &mut [u16],
) -> Result<Option<usize>, EmitError> {
    let nkeep = {
        let (mut r, mut piles) = g.regions_piles();
        let mut dr = d.regions();
        let full = if J::RECORDS_EVENTS {
            // A `Full` rollback restores the log too: a mark with no `FULL`
            // record (opened under another mode, or corrupt) is refused
            // rather than leaving rolled-back rows in the log.
            // A handle no open mark holds is `NoMark` first, as the other
            // modes report it.
            let held =
                r.mb.mark((h.0 & 0xff) as usize)
                    .is_some_and(|m| m.buffer_at == h.0 >> 8);
            if !held {
                return Err(EmitError::Mark(MarkError::NoMark));
            }
            let corrupt = EmitError::Mark(MarkError::Corrupt(h.0 >> 8));
            Some(r.mb.full_mark(h).ok_or(corrupt)?)
        } else {
            None
        };
        // A `Full` mark the ring has wrapped past is refused before any
        // store byte moves, so a refused rollback changes nothing (14).
        if let Some(fm) = full {
            log.check(fm)
                .map_err(|e| EmitError::Mark(MarkError::FullLog(e)))?;
        }
        let used_now = r.control.used as usize;
        // The mark buffer walks its records while the target writes every
        // other region: split it out in place, no copy of it.
        let mut stub = ();
        let (state, nkeep, facets, frames_hi) = {
            let (mb, mut rest) = regions::split_marks(&mut r, &mut stub);
            let mut t = Restore {
                r: &mut rest,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            let (state, nkeep) = match mb.rollback_kept(h, &mut t, keeps, words) {
                Ok(x) => x,
                Err(MarkError::Capacity(CapacityExceeded {
                    what: Capacity::KeepOut,
                    ..
                })) if words.is_empty() => return Ok(None),
                Err(e) => return Err(EmitError::Mark(e)),
            };
            (state, nkeep, t.facets, t.frames_hi)
        };
        let hi = used_now.max(frames_hi).min(r.frames.len());
        // Bytes above the mark's `used` were zero at the mark (control.rs).
        let lo = (state.used as usize).min(hi);
        if let Some(x) = r.frames.get_mut(lo..hi) {
            x.fill(0);
        }
        let moved = restore_control(r.control, &state);
        let facets = super::unpaid::undone(&r, &mut dr, facets | control_bit(moved));
        dr.bump(facets);
        if let Some(fm) = full {
            log.restore(fm)
                .map_err(|e| EmitError::Mark(MarkError::FullLog(e)))?;
        }
        nkeep
    };
    let kept = keeps
        .get_mut(..nkeep)
        .ok_or(EmitError::Mark(MarkError::NoMark))?;
    reemit_keeps::<J, L, G>(g, d, log, kept, words)?;
    Ok(Some(nkeep))
}

/// Re-emits the keep records in order under a mark of their own (an outer
/// mark's records, or a top-level one): an error at any of them rolls that
/// mark back, so either every keep event is folded or none is (03 "Keep
/// records"). A kept random result is re-emitted as recorded, never redrawn
/// from the restored generator (CR 734.1). Each kept row is a batch of one
/// with a fresh id from `next_batch` (the rollback gave its old one back),
/// so a replay takes the id the row names (#486); `keeps` holds the rows as
/// re-emitted.
fn reemit_keeps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    keeps: &mut [Event],
    words: &[u16],
) -> Result<(), EmitError> {
    if keeps.is_empty() {
        return Ok(());
    }
    let tmp = open_mark_logged::<J, L, G>(g, log)?;
    for slot in keeps.iter_mut() {
        if matches!(slot.event_kind(), Some(K::Shuffle | K::Chance)) {
            *slot = slot.with_flags(SourceFlag::Tape as u8);
        }
        let fresh = next_batch(g).map(|b| slot.batch = b);
        if let Err(e) = fresh.and_then(|()| emit::<J, L, G>(g, d, log, slot, words).map(|_| ())) {
            rollback::<J, L, G>(g, d, log, tmp, &mut [], &[])?;
            return Err(e);
        }
    }
    close_mark_logged::<J, L, G>(g, log, tmp).map_err(EmitError::Mark)
}
