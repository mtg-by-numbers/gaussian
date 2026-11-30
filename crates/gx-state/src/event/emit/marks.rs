//! Undo marks: open, close, keep and rollback (03 "Undo marks", D6, CR 734.1).

use super::*;
use crate::store::d07_replacement::Shield;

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

fn restore_control(c: &mut Control, m: &MarkState) {
    c.top = m.top;
    c.used = m.used;
    c.depth = m.depth;
    c.flags = m.cflags;
    let d = m.decision;
    c.seat = d[0];
    c.answerer = d[1];
    c.dkind = d[2];
    c.dflags = d[3];
    c.frame = u16::from_le_bytes([d[4], d[5]]);
    c.count = u16::from_le_bytes([d[6], d[7]]);
}

/// Opens an undo mark (CR 601.2a, 602.2a; 03 "Undo marks"): saves the
/// control header and decision record and, under `Full`, the log's
/// [`FullMark`](journal::FullMark) as the mark's first record.
pub fn open_mark<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &L,
) -> Result<MarkHandle, CapacityExceeded> {
    let r = g.regions();
    let state = mark_state(r.control);
    let h = r.mb.open(state)?;
    if J::RECORDS_EVENTS
        && let Err(e) = r.mb.push_full(&log.mark())
    {
        // The mark was just opened and holds no record: closing it undoes the open.
        let _ = r.mb.close(h);
        return Err(e);
    }
    Ok(h)
}

/// Closes the newest mark (`CastCommitted`).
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
            .map(|h| r.zones[h].len as usize);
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

/// The facets a slot restore of bytes `off..off + len` sets dirty (F32, P10):
/// each restored byte's own facet from the slot byte table, except the
/// status word, whose bits each own a different facet: there only the
/// facets of the bits the restore flipped (`was` to `now`). A rolled-back
/// tap then sets `TAPPED` dirty, not every status facet with `CHARS_BASE`,
/// so a rollback no longer forces a full `ce` and `chars` refresh.
fn slot_restore_facets(off: usize, len: usize, was: u16, now: u16) -> FacetSet {
    let (st, st_end, end) = (slot_at::STATUS, slot_at::STATUS + 2, off + len);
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
    facets: FacetSet,
    /// End of the highest frame bytes restored.
    frames_hi: usize,
}

impl<B: MarkOps> Restore<'_, '_, '_, B> {
    /// A shield restore: one row's `remaining`, or a whole freed row (F22).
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

    fn order(&mut self, slot: u16, p: &[u8]) -> bool {
        if p.len() != 8 {
            return false;
        }
        let (flags, hf, pf, ht, pt) = (
            p[0],
            p[1] as usize,
            u16::from_le_bytes([p[2], p[3]]) as usize,
            p[4] as usize,
            u16::from_le_bytes([p[6], p[7]]) as usize,
        );
        let r = &mut *self.r;
        if flags & ORDER_INSERTED != 0 {
            if ht >= r.zones.len() || pt >= r.zones[ht].len as usize {
                return false;
            }
            if r.order[r.zones[ht].start as usize + pt] != slot {
                return false;
            }
            zone::remove(r.order, r.zones, ht, pt);
        }
        if flags & ORDER_REMOVED != 0 {
            if hf >= r.zones.len() || zone::used(r.zones) >= r.order.len() {
                return false;
            }
            zone::insert(r.order, r.zones, hf, pf, slot);
        }
        self.facets |= facet::ORDER;
        self.d.set_dirty_slot(slot as usize, facet::ORDER);
        true
    }

    fn word(&mut self, pool_id: u16, off: usize, p: &[u8]) -> bool {
        if p.len() != 4 || !off.is_multiple_of(4) {
            return false;
        }
        let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        let per_set = self.r.locked.len() / 16;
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

impl<B: MarkOps> UndoTarget for Restore<'_, '_, '_, B> {
    fn restore(&mut self, rec: &UndoRec, p: &[u8]) -> bool {
        let (t, off) = (rec.target as usize, rec.offset as usize);
        match rec.region {
            region::SLOT => {
                if t >= self.r.slots.len() || off + p.len() > SLOT_BYTES {
                    return false;
                }
                let (was, linked) = (self.r.slots[t].status, self.r.slots[t].attached);
                let mut b = bytes::slot_to_bytes(&self.r.slots[t]);
                b[off..off + p.len()].copy_from_slice(p);
                self.r.slots[t] = bytes::slot_from_bytes(&b);
                let f = slot_restore_facets(off, p.len(), was, self.r.slots[t].status);
                self.d.set_dirty_slot(t, f);
                self.facets |= f;
                // A restored `attached` link moves the slot between hosts:
                // they go dirty as `emit` set them (`hosts_moved`, W6-1).
                if off < slot_at::ATTACHED + 4 && off + p.len() > slot_at::ATTACHED {
                    let now = self.r.slots[t].attached;
                    for h in super::attach::hosts_moved(linked, now)
                        .into_iter()
                        .flatten()
                    {
                        self.d.set_dirty_slot(usize::from(h), facet::ATTACH);
                    }
                }
                true
            }
            region::SEAT => {
                if t >= self.r.seats.len() || off + p.len() > bytes::SEAT_BYTES {
                    return false;
                }
                let mut b = bytes::seat_to_bytes(&self.r.seats[t]);
                b[off..off + p.len()].copy_from_slice(p);
                self.r.seats[t] = bytes::seat_from_bytes(&b);
                let f = verify::seat_range_facets(off, p.len());
                self.d.set_dirty_seat(t, f);
                self.facets |= f;
                true
            }
            region::HEADER => {
                if off + p.len() > header_at::END {
                    return false;
                }
                let old = self.r.header_image();
                let mut b = old;
                b[off..off + p.len()].copy_from_slice(p);
                self.r.set_header_image(&b);
                self.header_seats(&old, &b);
                self.facets |= verify::header_range_facets(off, p.len());
                true
            }
            region::ORDER => self.order(rec.target, p),
            region::POOLS => match rec.target {
                pool::COUNTER_CELLS => {
                    let c = off / CELL_BYTES;
                    if !off.is_multiple_of(CELL_BYTES)
                        || p.len() != CELL_BYTES
                        || c >= self.r.counter_spill.len()
                    {
                        return false;
                    }
                    let mut b = [0u8; CELL_BYTES];
                    b.copy_from_slice(p);
                    let cell = bytes::cell_from_bytes(&b);
                    let owner = self.r.counter_spill[c].slot;
                    self.r.counter_spill[c] = cell;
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
                if t >= self.r.history.len() || p.len() != 2 || !off.is_multiple_of(2) || id >= 64 {
                    return false;
                }
                self.r.history[t][id] = u16::from_le_bytes([p[0], p[1]]);
                let f = tally::facet_of(id);
                self.d.set_dirty_seat(t, f);
                self.facets |= f;
                true
            }
            region::CONTROL => self.control(rec.target, off, p),
            region::COMBAT => {
                self.facets |= facet::COMBAT;
                super::combat::restore(self.r, self.d, rec.target, off, p)
            }
            reg => self.records(reg, rec.target, off, p),
        }
    }
}

impl<B: MarkOps> Restore<'_, '_, '_, B> {
    /// The record regions: `ce` records (06) and the trigger records,
    /// pending area, delayed records and LKI rows (08, D17).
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

impl<B: MarkOps> Restore<'_, '_, '_, B> {
    /// Seat dirty bits for restored header seat fields (F8): the game
    /// fields' seats get `GameSetup`'s write-set, as its `emit` set them; the left mask's changed
    /// seats get `SEAT_STATUS`; the old and new active and priority seats get
    /// `TURN | CONTROL`.
    fn header_seats(&mut self, old: &[u8], new: &[u8]) {
        let n = self.r.n;
        // The game fields `GameSetup` writes: the seats it set dirty, under
        // either seat count (`setup_seats`).
        let byte = |b: &[u8], i: usize| b.get(i).copied().unwrap_or(0);
        let game = [header_at::N_SEATS, header_at::STARTING, header_at::FORMAT]
            .iter()
            .any(|&i| byte(old, i) != byte(new, i))
            || (byte(old, header_at::FLAGS) ^ byte(new, header_at::FLAGS)) & verify::AUTOPAY != 0;
        if game {
            let f = WRITES[K::GameSetup as usize];
            let (a, b) = (byte(old, header_at::N_SEATS), byte(new, header_at::N_SEATS));
            let mut m = super::seats::setup_seats(a, n) | super::seats::setup_seats(b, n);
            while m != 0 {
                self.d.set_dirty_seat(m.trailing_zeros() as usize, f);
                m &= m - 1;
            }
        }
        let mut left = (old[header_at::LEFT] ^ new[header_at::LEFT]) as u32 & ((1 << n) - 1);
        while left != 0 {
            self.d
                .set_dirty_seat(left.trailing_zeros() as usize, facet::SEAT_STATUS);
            left &= left - 1;
        }
        for i in [2, 3] {
            if old[i] != new[i] {
                for s in [old[i], new[i]] {
                    if (s as usize) < n {
                        self.d
                            .set_dirty_seat(s as usize, facet::TURN | facet::CONTROL);
                    }
                }
            }
        }
    }

    fn control(&mut self, target: u16, off: usize, p: &[u8]) -> bool {
        use super::control::{plan_from_bytes, plan_to_bytes, target as t};
        match target {
            t::TURN_PLAN => {
                if off + p.len() > TurnPlan::SIZE {
                    return false;
                }
                let mut b = plan_to_bytes(self.r.turn_plan);
                b[off..off + p.len()].copy_from_slice(p);
                *self.r.turn_plan = plan_from_bytes(&b);
                self.facets |= facet::TURN_PLAN;
                true
            }
            t::FRAMES => match self.r.frames.get_mut(off..off + p.len()) {
                Some(dst) => {
                    dst.copy_from_slice(p);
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
        let mut r = g.regions();
        let mut dr = d.regions();
        let full = if J::RECORDS_EVENTS {
            // A `Full` rollback restores the log too: a mark with no `FULL`
            // record (opened under another mode, or corrupt) is refused
            // rather than leaving rolled-back rows in the log (REVIEW-220 F6).
            // A handle no open mark holds is `NoMark` first, as the other
            // modes report it (REVIEW-main-c078104 F31).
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
        // other region: split it out in place, no copy of it (REVIEW-220 F3).
        let mut stub = MarkBuffer::<STUB_BYTES>::ZERO;
        let (state, nkeep, facets, frames_hi) = {
            let (mb, mut rest) = split_marks(&mut r, &mut stub);
            let mut t = Restore {
                r: &mut rest,
                d: &mut dr,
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
        restore_control(r.control, &state);
        dr.bump(facets | facet::CONTROL);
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

/// The stand-in mark buffer a restore target holds while the real one is
/// borrowed by its own walk: the smallest valid buffer.
const STUB_BYTES: usize = 16;

/// Splits the mark buffer out of `r`: the buffer, and the same regions over
/// a stand-in buffer (`stub`) that `Restore` never reads.
fn split_marks<'x, B: ?Sized>(
    r: &'x mut Regions<'_, B>,
    stub: &'x mut MarkBuffer<STUB_BYTES>,
) -> (&'x mut B, Regions<'x, MarkBuffer<STUB_BYTES>>) {
    let Regions {
        n,
        slots,
        free,
        order,
        zones,
        index,
        seat_fields,
        rng,
        next_ts,
        batch_next,
        slot_high,
        seats,
        counter_spill,
        cmd_damage,
        counter_free,
        locked,
        ce,
        ce_free,
        locked_free,
        shields,
        shields_free,
        pending,
        pending_free,
        delayed,
        delayed_free,
        trig_records,
        trig_free,
        lki,
        lki_free,
        targets,
        targets_free,
        choices,
        choices_free,
        history,
        control,
        turn_plan,
        frames,
        combat,
        combatants,
        block_pairs,
        mb,
    } = r;
    let rest = Regions {
        n: *n,
        slots,
        free,
        order,
        zones,
        index,
        seat_fields,
        rng,
        next_ts,
        batch_next,
        slot_high,
        seats,
        counter_spill,
        cmd_damage,
        counter_free,
        locked,
        ce,
        ce_free,
        locked_free,
        shields,
        shields_free,
        pending,
        pending_free,
        delayed,
        delayed_free,
        trig_records,
        trig_free,
        lki,
        lki_free,
        targets,
        targets_free,
        choices,
        choices_free,
        history,
        control,
        turn_plan,
        frames,
        combat,
        combatants,
        block_pairs,
        mb: stub,
    };
    (mb, rest)
}

/// Re-emits the keep records in order under a mark of their own (an outer
/// mark's records, or a top-level one): an error at any of them rolls that
/// mark back, so either every keep event is folded or none is (F7; 03 "Keep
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
    let tmp = open_mark::<J, L, G>(g, log)?;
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
    close_mark(g, tmp).map_err(EmitError::Mark)
}

/// An event batch's all-or-nothing guard (03 "Savepoints"): a savepoint
/// under the newest open mark, so the batch takes no mark level, or, with no
/// mark open, a mark of its own (records are kept only under a mark).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Guard {
    /// A mark opened for the batch.
    Mark(MarkHandle),
    /// A savepoint, with the control header and decision record and the
    /// `Full` journal mark as they stood when it was opened.
    Save {
        /// The buffer position.
        sp: Savepoint,
        /// The control header and decision record.
        state: MarkState,
        /// The `Full` log's mark (zero under the other modes).
        full: FullMark,
    },
}

/// Opens a batch guard ([`Guard`]): a savepoint when a mark is open, else a
/// mark ([`open_mark`]).
pub fn guard<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    log: &L,
) -> Result<Guard, CapacityExceeded> {
    let r = g.regions();
    let state = mark_state(r.control);
    // A savepoint under the newest mark, or a bare one with none open: no
    // mark level is taken either way (03 "Savepoints").
    let sp = r.mb.bare(state.used);
    let full = if J::RECORDS_EVENTS {
        log.mark()
    } else {
        FullMark::ZERO
    };
    Ok(Guard::Save { sp, state, full })
}

/// Commits a batch guard: closes its mark, or releases its savepoint (its
/// records stay with the enclosing mark).
pub fn commit_guard<G: EmitStore + ?Sized>(g: &mut G, guard: Guard) -> Result<(), MarkError> {
    match guard {
        Guard::Mark(h) => close_mark(g, h),
        Guard::Save { sp, .. } => {
            g.regions().mb.release(sp);
            Ok(())
        }
    }
}

/// Undoes a batch guard: [`rollback`] to its mark, or back to its
/// savepoint, restoring every store field written since it, the control
/// header and decision record, and under `Full` the log (D6, CR 734.1).
pub fn undo_guard<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    guard: Guard,
) -> Result<(), EmitError> {
    let (sp, state, full) = match guard {
        Guard::Mark(h) => return rollback::<J, L, G>(g, d, log, h, &mut [], &[]).map(|_| ()),
        Guard::Save { sp, state, full } => (sp, state, full),
    };
    let mark = |e| EmitError::Mark(MarkError::FullLog(e));
    if J::RECORDS_EVENTS {
        log.check(full).map_err(mark)?;
    }
    let mut r = g.regions();
    let mut dr = d.regions();
    let used_now = r.control.used as usize;
    let mut stub = MarkBuffer::<STUB_BYTES>::ZERO;
    let (facets, frames_hi) = {
        let (mb, mut rest) = split_marks(&mut r, &mut stub);
        let mut t = Restore {
            r: &mut rest,
            d: &mut dr,
            facets: 0,
            frames_hi: 0,
        };
        mb.rollback_to(sp, &mut t).map_err(EmitError::Mark)?;
        (t.facets, t.frames_hi)
    };
    // As a mark's rollback: bytes above the saved `used` were zero then.
    let hi = used_now.max(frames_hi).min(r.frames.len());
    let lo = (state.used as usize).min(hi);
    if let Some(x) = r.frames.get_mut(lo..hi) {
        x.fill(0);
    }
    restore_control(r.control, &state);
    dr.bump(facets | facet::CONTROL);
    if J::RECORDS_EVENTS {
        log.restore(full).map_err(mark)?;
    }
    Ok(())
}
