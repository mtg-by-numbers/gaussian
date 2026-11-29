//! `emit`: the one mutation door (03 "Algorithms", D4). It journals, folds,
//! sets dirty and bumps generations, and never probes, derives or suspends.
//!
//! Every fold runs in three steps, so a failed emit changes nothing:
//! validate the operands; journal the prior bytes of every store field it
//! will write (only while an undo mark is open, D6); then write. A capacity
//! stall or a bad operand returns an [`EmitError`], and the journal records
//! the attempt pushed are dropped. Nothing panics and nothing allocates.
//!
//! Journal records are prior bytes of a record range ([`journal::region`]),
//! with one compact exception: a zone fold's segment edit is one 8-byte
//! `ORDER` record (remove at (header, index), insert at (header, index)),
//! which rollback inverts, instead of the order array's moved bytes.

use super::bytes::{self, CELL_BYTES, SLOT_BYTES, seat_at, slot_at};
use super::facet::{self, FacetSet};
use super::verify;
use super::{Event, EventKind as K, Purpose, SEAT_NONE, SourceFlag, WRITES};
use super::{counter, designation, tally};
use crate::journal::{
    Capacity, CapacityExceeded, FullLog, Journal, MarkBuffer, MarkError, MarkHandle, MarkState,
    UndoRec, UndoTarget, pool, region,
};
use crate::rng::{ChanceSource, MAX_SHUFFLE, Rng, Xoshiro256, is_permutation};
use crate::store::ObjRef;
use crate::store::d01_store_identity_zones::{CounterCell, Seat, Slot};
use crate::store::d04_control_stack::Control;
use crate::zone::{self, Cause, END, MoveError, Parts, Pos, ZoneHeader, status};

// ---------------------------------------------------------------- errors

/// Why an emit, a batch or a rollback did nothing (the store is unchanged,
/// except after a [`MarkError::Target`] or [`MarkError::Corrupt`] rollback, a
/// verify-class failure).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EmitError {
    /// The `kind` byte names no kind.
    Undefined(u8),
    /// A defined kind whose fold does not exist yet (its store region is
    /// still a byte array, or it is reserved-for-deferred).
    Unsupported(K),
    /// An operand ObjRef that no longer resolves (CR 400.7); `act` drops these first.
    Stale(u32),
    /// An operand out of range for its kind (seat, counter id, bound, order).
    BadOperand(K),
    /// The zone fold refused the move.
    Move(MoveError),
    /// A capacity stall: counted, never a fork (D6).
    Capacity(CapacityExceeded),
    /// A `Chance` or `Shuffle` from `Rng` while the store's generator is all zero.
    Unseeded,
    /// A live random result that the store's generator does not reproduce.
    Divergence(K),
    /// A rollback or close that cannot run.
    Mark(MarkError),
}

impl From<CapacityExceeded> for EmitError {
    fn from(e: CapacityExceeded) -> Self {
        Self::Capacity(e)
    }
}
impl From<MoveError> for EmitError {
    fn from(e: MoveError) -> Self {
        Self::Move(e)
    }
}

// ---------------------------------------------------------------- regions

/// The store regions `emit` reads and writes, borrowed from one store
/// through its public fields (one body serves every seat count).
pub struct Regions<'a> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a mut [Slot],
    /// The free bitmap (set = free).
    pub free: &'a mut [u32],
    /// The order array.
    pub order: &'a mut [u16],
    /// The zone headers.
    pub zones: &'a mut [ZoneHeader],
    /// Zone number to header index.
    pub index: &'a [u8; 256],
    /// The header's seat fields (13).
    pub seat_fields: &'a mut [u8; 8],
    /// The header's generator state.
    pub rng: &'a mut [u8; 32],
    /// The header's next timestamp.
    pub next_ts: &'a mut u32,
    /// The header's next batch id.
    pub batch_next: &'a mut u16,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The counter spill cells.
    pub counter_spill: &'a mut [CounterCell],
    /// The counter spill free mask.
    pub counter_free: &'a mut [u32],
    /// The locked sets, flattened.
    pub locked: &'a mut [u32],
    /// This-turn tallies per seat.
    pub history: &'a mut [[u16; 64]],
    /// The control header and decision record.
    pub control: &'a mut Control,
    /// The undo mark buffer.
    pub mb: &'a mut MarkBuffer,
}

/// `derived`'s dirty bits and generations (03, D11).
pub struct DerivedRegions<'a> {
    /// u64 facet masks, LE: slots `0..S`, then seats.
    pub dirty: &'a mut [u8],
    /// u32 generations, LE: 64 facets, then 16 views.
    pub generations: &'a mut [u8],
    /// Slot count S.
    pub s: usize,
}

impl DerivedRegions<'_> {
    fn or_mask(&mut self, i: usize, f: FacetSet) {
        if let Some(b) = self.dirty.get_mut(8 * i..8 * i + 8) {
            let mut w = [0u8; 8];
            w.copy_from_slice(b);
            b.copy_from_slice(&(u64::from_le_bytes(w) | f).to_le_bytes());
        }
    }
    fn mask(&self, i: usize) -> FacetSet {
        let mut w = [0u8; 8];
        if let Some(b) = self.dirty.get(8 * i..8 * i + 8) {
            w.copy_from_slice(b);
        }
        u64::from_le_bytes(w)
    }
    /// Sets dirty facets `f` of slot `slot`.
    pub fn set_dirty_slot(&mut self, slot: usize, f: FacetSet) {
        if slot < self.s {
            self.or_mask(slot, f);
        }
    }
    /// Sets dirty facets `f` of seat `seat`.
    pub fn set_dirty_seat(&mut self, seat: usize, f: FacetSet) {
        self.or_mask(self.s + seat, f);
    }
    /// Slot `slot`'s dirty facets.
    pub fn dirty_slot(&self, slot: usize) -> FacetSet {
        self.mask(slot)
    }
    /// Seat `seat`'s dirty facets.
    pub fn dirty_seat(&self, seat: usize) -> FacetSet {
        self.mask(self.s + seat)
    }
    /// Facet bit `bit`'s generation.
    pub fn generation(&self, bit: usize) -> u32 {
        let mut w = [0u8; 4];
        if let Some(b) = self.generations.get(4 * bit..4 * bit + 4) {
            w.copy_from_slice(b);
        }
        u32::from_le_bytes(w)
    }
    /// One more generation for every facet in `f`. Generations only go up
    /// within a game epoch (D11); a u32 wraps after 2^32 bumps of one facet.
    pub fn bump(&mut self, f: FacetSet) {
        let mut m = f;
        while m != 0 {
            let bit = m.trailing_zeros() as usize;
            let g = self.generation(bit).wrapping_add(1);
            if let Some(b) = self.generations.get_mut(4 * bit..4 * bit + 4) {
                b.copy_from_slice(&g.to_le_bytes());
            }
            m &= m - 1;
        }
    }
}

/// A store `emit` folds into.
pub trait EmitStore {
    /// Its `derived`.
    type Derived: EmitDerived;
    /// The regions `emit` works on.
    fn regions(&mut self) -> Regions<'_>;
}

/// A `derived` `emit` sets dirty.
pub trait EmitDerived {
    /// Its dirty bits and generations.
    fn regions(&mut self) -> DerivedRegions<'_>;
}

macro_rules! layout {
    ($m:ident) => {
        impl EmitStore for crate::store::$m::Store {
            type Derived = crate::store::$m::Derived;
            fn regions(&mut self) -> Regions<'_> {
                Regions {
                    n: crate::store::$m::N,
                    slots: &mut self.slots,
                    free: &mut self.free,
                    order: &mut self.order,
                    zones: &mut self.zones,
                    index: &crate::store::$m::ZONE_HEADER_IDX,
                    seat_fields: &mut self.header.seat_fields,
                    rng: &mut self.header.rng,
                    next_ts: &mut self.header.next_ts,
                    batch_next: &mut self.header.batch_next,
                    seats: &mut self.seats,
                    counter_spill: &mut self.counter_spill,
                    counter_free: &mut self.counter_free,
                    locked: self.locked.as_flattened_mut(),
                    history: &mut self.history,
                    control: &mut self.control,
                    mb: &mut self.mark_buffer,
                }
            }
        }
        impl EmitDerived for crate::store::$m::Derived {
            fn regions(&mut self) -> DerivedRegions<'_> {
                DerivedRegions {
                    dirty: &mut self.dirty,
                    generations: &mut self.generations,
                    s: crate::store::$m::S,
                }
            }
        }
    };
}
layout!(n4);
layout!(n8);

/// Header byte offsets the journal saves (01-header.toml).
mod header_at {
    pub const LEFT: usize = 4;
    pub const RNG: usize = 8;
    pub const NEXT_TS: usize = 40;
    pub const BATCH_NEXT: usize = 44;
    /// End of the header bytes `emit` writes.
    pub const END: usize = 46;
}

/// What a fold changed, for set-dirty.
#[derive(Clone, Copy, Default)]
struct Touched {
    slot: Option<u16>,
    seats: u16,
    library: Option<u8>,
}

/// A validated zone move.
#[derive(Clone, Copy)]
struct MovePlan {
    slot: u16,
    from: u8,
    to: u8,
    hf: Option<usize>,
    pf: usize,
    ht: Option<usize>,
    pt: usize,
}

const ORDER_REMOVED: u8 = 1;
const ORDER_INSERTED: u8 = 2;

impl<'a> Regions<'a> {
    /// The zone fold's regions.
    pub fn parts(&mut self) -> Parts<'_> {
        Parts {
            n: self.n,
            slots: self.slots,
            free: self.free,
            order: self.order,
            zones: self.zones,
            index: self.index,
            next_ts: self.next_ts,
            seats: self.seats,
            counter_spill: self.counter_spill,
            counter_free: self.counter_free,
            locked: self.locked,
        }
    }

    fn header_image(&self) -> [u8; header_at::END] {
        let mut b = [0u8; header_at::END];
        b[0..8].copy_from_slice(self.seat_fields);
        b[8..40].copy_from_slice(self.rng);
        b[40..44].copy_from_slice(&self.next_ts.to_le_bytes());
        b[44..46].copy_from_slice(&self.batch_next.to_le_bytes());
        b
    }

    fn set_header_image(&mut self, b: &[u8; header_at::END]) {
        self.seat_fields.copy_from_slice(&b[0..8]);
        self.rng.copy_from_slice(&b[8..40]);
        *self.next_ts = u32::from_le_bytes([b[40], b[41], b[42], b[43]]);
        *self.batch_next = u16::from_le_bytes([b[44], b[45]]);
    }

    // ------------------------------------------------ journal

    fn save(
        &mut self,
        reg: u8,
        target: u16,
        offset: usize,
        prior: &[u8],
        ev: u16,
    ) -> Result<(), EmitError> {
        let rec = UndoRec {
            region: reg,
            len: 0,
            target,
            offset: offset as u16,
            event: ev,
        };
        self.mb.push(rec, prior)?;
        Ok(())
    }

    fn save_slot(&mut self, si: usize, off: usize, len: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::slot_to_bytes(&self.slots[si]);
        self.save(region::SLOT, si as u16, off, &b[off..off + len], ev)
    }

    fn save_seat(&mut self, s: usize, off: usize, len: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::seat_to_bytes(&self.seats[s]);
        self.save(region::SEAT, s as u16, off, &b[off..off + len], ev)
    }

    fn save_header(&mut self, off: usize, len: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = self.header_image();
        self.save(region::HEADER, 0, off, &b[off..off + len], ev)
    }

    fn save_word(&mut self, pool_id: u16, word: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = match pool_id {
            pool::FREE => self.free[word],
            pool::COUNTER_FREE => self.counter_free[word],
            _ => self.locked[word],
        };
        self.save(region::POOLS, pool_id, 4 * word, &w.to_le_bytes(), ev)
    }

    fn save_cell(&mut self, cell: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::cell_to_bytes(&self.counter_spill[cell]);
        self.save(
            region::POOLS,
            pool::COUNTER_CELLS,
            CELL_BYTES * cell,
            &b,
            ev,
        )
    }

    fn save_tally(&mut self, s: usize, id: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let v = self.history[s][id];
        self.save(region::HISTORY, s as u16, 2 * id, &v.to_le_bytes(), ev)
    }

    // ------------------------------------------------ resolve

    fn live(&self, a: u32) -> Result<usize, EmitError> {
        crate::store::resolve(self.slots, ObjRef::from_u32(a))
            .map(|s| s as usize)
            .ok_or(EmitError::Stale(a))
    }

    fn seat(&self, ev: &Event, k: K) -> Result<usize, EmitError> {
        let s = ev.seat() as usize;
        if s < self.n && s < self.seats.len() {
            Ok(s)
        } else {
            Err(EmitError::BadOperand(k))
        }
    }

    // ------------------------------------------------ zone moves

    /// Validates a move as `Parts::move_slot` will, and finds its segment edit.
    fn plan_move(&self, slot: u16, from: u8, to: u8, pos: Pos) -> Result<MovePlan, EmitError> {
        let si = slot as usize;
        if si >= self.slots.len() {
            return Err(MoveError::BadSlot.into());
        }
        if self.slots[si].zone != from {
            return Err(MoveError::NotInZone.into());
        }
        let hf = zone::header_of(self.index, from);
        let ht = zone::header_of(self.index, to);
        if (from != zone::NONE && hf.is_none()) || (to != zone::NONE && ht.is_none()) {
            return Err(MoveError::BadZone.into());
        }
        if from == zone::NONE && !zone::bit(self.free, si) {
            return Err(MoveError::NotFree.into());
        }
        let mut plan = MovePlan {
            slot,
            from,
            to,
            hf: None,
            pf: 0,
            ht: None,
            pt: 0,
        };
        if from != to {
            if let Some(h) = hf {
                plan.pf =
                    zone::position(self.order, self.zones, h, slot).ok_or(MoveError::NotInZone)?;
                plan.hf = Some(h);
            }
            if let Some(h) = ht {
                let len = self.zones[h].len as usize;
                plan.pt = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => len,
                    Pos::FromTop(k) => (k as usize).min(len),
                };
                plan.ht = Some(h);
            }
        }
        Ok(plan)
    }

    /// Journals every field the move will write (D6).
    fn journal_move(&mut self, p: &MovePlan, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let si = p.slot as usize;
        self.save_slot(si, 0, SLOT_BYTES, ev)?;
        if p.hf.is_some() || p.ht.is_some() {
            let flags = if p.hf.is_some() { ORDER_REMOVED } else { 0 }
                | if p.ht.is_some() { ORDER_INSERTED } else { 0 };
            let pf = (p.pf as u16).to_le_bytes();
            let pt = (p.pt as u16).to_le_bytes();
            let rec = [
                flags,
                p.hf.unwrap_or(0) as u8,
                pf[0],
                pf[1],
                p.ht.unwrap_or(0) as u8,
                0,
                pt[0],
                pt[1],
            ];
            self.save(region::ORDER, p.slot, 0, &rec, ev)?;
        }
        if p.from == zone::NONE || p.to == zone::NONE {
            self.save_word(pool::FREE, si / 32, ev)?;
        }
        if p.to != zone::NONE {
            self.save_header(header_at::NEXT_TS, 4, ev)?;
        }
        let mut cell = self.slots[si].spill;
        let mut steps = 0;
        while cell != END
            && (cell as usize) < self.counter_spill.len()
            && steps < self.counter_spill.len()
        {
            self.save_cell(cell as usize, ev)?;
            self.save_word(pool::COUNTER_FREE, cell as usize / 32, ev)?;
            cell = self.counter_spill[cell as usize].next;
            steps += 1;
        }
        let words = self.locked.len() / 16;
        for set in 0..16 {
            let w = set * words + si / 32;
            if self.locked[w] & (1 << (si % 32)) != 0 {
                self.save_word(pool::LOCKED, w, ev)?;
            }
        }
        Ok(())
    }

    fn fold_zone_move(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::ZoneMove;
        let cause = Cause::from_u8(ev.cause).ok_or(EmitError::BadOperand(k))?;
        let (to, pos) = zone::unpack_dest(ev.c());
        let create = cause == Cause::Create;
        let si = if create {
            let r = ObjRef::from_u32(ev.a);
            r.slot as usize
        } else {
            self.live(ev.a)?
        };
        if si >= self.slots.len() {
            return Err(MoveError::BadSlot.into());
        }
        let from = if create {
            zone::NONE
        } else {
            self.slots[si].zone
        };
        if (from == zone::NONE) != create || (to == zone::NONE) != (cause == Cause::Cease) {
            return Err(MoveError::BadCause.into());
        }
        let (card, face, owner) = (ev.b as u16, (ev.b >> 16) as u8, (ev.b >> 24) as u8);
        if create && owner as usize >= self.n {
            return Err(EmitError::BadOperand(k));
        }
        let plan = self.plan_move(si as u16, from, to, pos)?;
        self.journal_move(&plan, ev.batch)?;
        if create {
            self.slots[si].card = card;
            self.slots[si].face = face;
            self.slots[si].set_owner(owner);
        }
        let r = self.parts().zone_move(si as u16, from, to, pos, cause)?;
        Ok((
            r,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    fn fold_draw(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Draw;
        let s = self.seat(ev, k)?;
        let lib = zone::library(s);
        let top = zone::segment(self.order, self.zones, self.index, lib)
            .first()
            .copied();
        let t = Touched {
            seats: 1 << s,
            ..Touched::default()
        };
        match top {
            None => {
                if ev.a != 0 {
                    return Err(EmitError::Stale(ev.a));
                }
                self.save_seat(s, seat_at::FLAGS, 1, ev.batch)?;
                self.parts().draw(s)?;
                Ok((ObjRef::NONE, t))
            }
            Some(slot) => {
                let want = ObjRef {
                    slot,
                    incarnation: self.slots[slot as usize].incarnation,
                };
                if ev.a != want.to_u32() {
                    return Err(EmitError::Stale(ev.a));
                }
                let plan = self.plan_move(slot, lib, zone::hand(s), Pos::Bottom)?;
                self.journal_move(&plan, ev.batch)?;
                self.save_tally(s, tally::DRAWS, ev.batch)?;
                let r = self.parts().draw(s)?.unwrap_or(ObjRef::NONE);
                self.history[s][tally::DRAWS] = self.history[s][tally::DRAWS].saturating_add(1);
                Ok((
                    r,
                    Touched {
                        slot: Some(slot),
                        ..t
                    },
                ))
            }
        }
    }

    fn fold_push_spell(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let from = self.slots[si].zone;
        let plan = self.plan_move(si as u16, from, zone::stack(self.n), Pos::Top)?;
        self.journal_move(&plan, ev.batch)?;
        let r = self.parts().push_spell(si as u16)?;
        Ok((
            r,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    // ------------------------------------------------ status, damage, life

    fn fold_tap(&mut self, ev: &Event, tap: bool) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        let st = &mut self.slots[si].status;
        if tap {
            *st |= status::TAPPED;
        } else {
            *st &= !status::TAPPED;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    fn fold_damage(&mut self, ev: &Event, mark: bool) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        let s = &mut self.slots[si];
        if mark {
            let n = ev.c().min(u16::MAX as u32) as u16;
            s.damage = s.damage.saturating_add(n);
            if ev.flags() & 1 != 0 {
                s.status |= status::DEATHTOUCHED;
            }
        } else {
            s.damage = 0;
            s.status &= !status::DEATHTOUCHED;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    fn fold_life(&mut self, ev: &Event, gain: bool) -> Result<(ObjRef, Touched), EmitError> {
        let k = if gain { K::GainLife } else { K::LoseLife };
        let s = self.seat(ev, k)?;
        let n = ev.b.min(i32::MAX as u32) as i32;
        let id = if gain {
            tally::LIFE_GAINED
        } else {
            tally::LIFE_LOST
        };
        self.save_seat(s, seat_at::LIFE, 4, ev.batch)?;
        self.save_tally(s, id, ev.batch)?;
        let life = &mut self.seats[s].life;
        *life = if gain {
            life.saturating_add(n)
        } else {
            life.saturating_sub(n)
        };
        let t = &mut self.history[s][id];
        *t = t.saturating_add(ev.b.min(u16::MAX as u32) as u16);
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    // ------------------------------------------------ counters

    fn fold_counters(&mut self, ev: &Event, add: bool) -> Result<(ObjRef, Touched), EmitError> {
        let k = if add {
            K::AddCounters
        } else {
            K::RemoveCounters
        };
        let id = (ev.c() & 0xff) as u8;
        let n = ev.c() >> 8;
        if ev.seat() != SEAT_NONE {
            let s = self.seat(ev, k)?;
            let off = match id {
                counter::POISON => seat_at::POISON,
                counter::RAD => seat_at::RAD,
                counter::ENERGY => seat_at::ENERGY,
                _ => return Err(EmitError::BadOperand(k)),
            };
            self.save_seat(s, off, 2, ev.batch)?;
            let seat = &mut self.seats[s];
            let v = match id {
                counter::POISON => &mut seat.poison,
                counter::RAD => &mut seat.rad,
                _ => &mut seat.energy,
            };
            let n = n.min(u16::MAX as u32) as u16;
            *v = if add {
                v.saturating_add(n)
            } else {
                v.saturating_sub(n)
            };
            return Ok((
                ObjRef::NONE,
                Touched {
                    seats: 1 << s,
                    ..Touched::default()
                },
            ));
        }
        if id == 0 {
            return Err(EmitError::BadOperand(k));
        }
        let si = self.live(ev.a)?;
        let t = Touched {
            slot: Some(si as u16),
            ..Touched::default()
        };
        if n == 0 {
            return Ok((ObjRef::NONE, t));
        }
        // Find the kind: inline cells, then the spill chain.
        let inline = [
            self.slots[si].counters_0,
            self.slots[si].counters_1,
            self.slots[si].counters_2,
        ];
        let hit_inline = inline.iter().position(|&c| c & 0xff == id as u32 && c != 0);
        let (mut prev, mut cell, mut hit_spill, mut last) = (END, self.slots[si].spill, None, END);
        let mut steps = 0;
        while cell != END
            && (cell as usize) < self.counter_spill.len()
            && steps < self.counter_spill.len()
        {
            let c = self.counter_spill[cell as usize];
            if hit_spill.is_none() && c.cell & 0xff == id as u32 && c.cell != 0 {
                hit_spill = Some((prev, cell));
            }
            last = cell;
            prev = cell;
            cell = c.next;
            steps += 1;
        }
        let bump = |c: u32| -> u32 {
            let have = c >> 8;
            let now = if add {
                (have + n).min(0xFF_FFFF)
            } else {
                have.saturating_sub(n)
            };
            if now == 0 { 0 } else { id as u32 | now << 8 }
        };
        if let Some(i) = hit_inline {
            self.save_slot(si, slot_at::COUNTERS_0 + 4 * i, 4, ev.batch)?;
            let v = bump(inline[i]);
            let s = &mut self.slots[si];
            match i {
                0 => s.counters_0 = v,
                1 => s.counters_1 = v,
                _ => s.counters_2 = v,
            }
            return Ok((ObjRef::NONE, t));
        }
        if let Some((before, c)) = hit_spill {
            let ci = c as usize;
            let v = bump(self.counter_spill[ci].cell);
            self.save_cell(ci, ev.batch)?;
            if v != 0 {
                self.counter_spill[ci].cell = v;
                return Ok((ObjRef::NONE, t));
            }
            // Unlink and free the emptied cell.
            let next = self.counter_spill[ci].next;
            if before == END {
                self.save_slot(si, slot_at::SPILL, 2, ev.batch)?;
            } else {
                self.save_cell(before as usize, ev.batch)?;
            }
            self.save_word(pool::COUNTER_FREE, ci / 32, ev.batch)?;
            if before == END {
                self.slots[si].spill = next;
            } else {
                self.counter_spill[before as usize].next = next;
            }
            self.counter_spill[ci] = zone::FREE_CELL;
            zone::set_bit(self.counter_free, ci, true);
            return Ok((ObjRef::NONE, t));
        }
        if !add {
            return Ok((ObjRef::NONE, t));
        }
        let v = id as u32 | n.min(0xFF_FFFF) << 8;
        if let Some(i) = inline.iter().position(|&c| c == 0) {
            self.save_slot(si, slot_at::COUNTERS_0 + 4 * i, 4, ev.batch)?;
            let s = &mut self.slots[si];
            match i {
                0 => s.counters_0 = v,
                1 => s.counters_1 = v,
                _ => s.counters_2 = v,
            }
            return Ok((ObjRef::NONE, t));
        }
        let cells = self.counter_spill.len();
        let Some(ci) = (0..cells).find(|&i| zone::bit(self.counter_free, i)) else {
            return Err(CapacityExceeded {
                what: Capacity::Counters,
                need: 1,
                free: 0,
            }
            .into());
        };
        self.save_cell(ci, ev.batch)?;
        self.save_word(pool::COUNTER_FREE, ci / 32, ev.batch)?;
        if last == END {
            self.save_slot(si, slot_at::SPILL, 2, ev.batch)?;
        } else {
            self.save_cell(last as usize, ev.batch)?;
        }
        self.counter_spill[ci] = CounterCell {
            cell: v,
            stamp: 0,
            next: END,
            slot: si as u16,
        };
        zone::set_bit(self.counter_free, ci, false);
        if last == END {
            self.slots[si].spill = ci as u16;
        } else {
            self.counter_spill[last as usize].next = ci as u16;
        }
        Ok((ObjRef::NONE, t))
    }

    // ------------------------------------------------ randomness

    fn generator(&self) -> Result<Xoshiro256, EmitError> {
        Xoshiro256::from_bytes(self.rng).ok_or(EmitError::Unseeded)
    }

    fn fold_chance(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Chance;
        let purpose = Purpose::from_u8(ev.cause).ok_or(EmitError::BadOperand(k))?;
        let source = SourceFlag::from_u8(ev.flags()).ok_or(EmitError::BadOperand(k))?;
        let (bound, value) = (ev.a, ev.b);
        if bound == 0 || value >= bound {
            return Err(EmitError::BadOperand(k));
        }
        if source == SourceFlag::Rng {
            let mut r = Rng::new(self.generator()?);
            let v = r
                .chance(purpose, bound)
                .map_err(|_| EmitError::BadOperand(k))?;
            if v != value {
                return Err(EmitError::Divergence(k));
            }
            self.save_header(header_at::RNG, 32, ev.batch)?;
            *self.rng = r.state.to_bytes();
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    fn fold_shuffle(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Shuffle;
        let s = self.seat(ev, k)?;
        let source = SourceFlag::from_u8(ev.flags()).ok_or(EmitError::BadOperand(k))?;
        let lib = zone::library(s);
        let h = zone::header_of(self.index, lib).ok_or(EmitError::BadOperand(k))?;
        let (start, len) = (self.zones[h].start as usize, self.zones[h].len as usize);
        if len > MAX_SHUFFLE {
            return Err(EmitError::BadOperand(k));
        }
        let at = ev.c() as usize;
        let staged = payload.get(at..at + len);
        let mut order = [0u16; MAX_SHUFFLE];
        let order = &mut order[..len];
        let mut next = None;
        if source == SourceFlag::Rng {
            let mut r = Rng::new(self.generator()?);
            r.shuffle(order).map_err(|_| EmitError::BadOperand(k))?;
            if let Some(st) = staged
                && len > 0
                && st != &order[..]
            {
                return Err(EmitError::Divergence(k));
            }
            next = Some(r.state);
        } else {
            let st = staged.ok_or(EmitError::BadOperand(k))?;
            if !is_permutation(st) {
                return Err(EmitError::BadOperand(k));
            }
            order.copy_from_slice(st);
        }
        if next.is_some() {
            self.save_header(header_at::RNG, 32, ev.batch)?;
        }
        for p in 0..len {
            let si = self.order[start + p] as usize;
            self.save_slot(si, 0, slot_at::STATUS, ev.batch)?;
            self.save_slot(si, slot_at::ORIGIN, 3, ev.batch)?;
        }
        // Gather the physical slices (D20), then write position p from order[p].
        let mut phys = [(0u16, 0u8, 0u8, 0u16, 0u8); MAX_SHUFFLE];
        for (p, ph) in phys.iter_mut().enumerate().take(len) {
            let sl = &self.slots[self.order[start + p] as usize];
            *ph = (sl.card, sl.face, sl.bits_owner, sl.origin, sl.cmdr);
        }
        for p in 0..len {
            let (card, face, own, origin, cmdr) = phys[order[p] as usize];
            let sl = &mut self.slots[self.order[start + p] as usize];
            sl.card = card;
            sl.face = face;
            sl.bits_owner = own;
            sl.origin = origin;
            sl.cmdr = cmdr;
            sl.incarnation = zone::next_incarnation(sl.incarnation);
            sl.known = 0;
        }
        if let Some(st) = next {
            *self.rng = st.to_bytes();
        }
        Ok((
            ObjRef::NONE,
            Touched {
                library: Some(s as u8),
                ..Touched::default()
            },
        ))
    }

    // ------------------------------------------------ designations, seats, tallies

    fn fold_designate(&mut self, ev: &Event, on: bool) -> Result<(ObjRef, Touched), EmitError> {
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

    fn fold_seat_leaves(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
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

    fn fold_tally(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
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

    fn fold(
        &mut self,
        kind: K,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        match kind {
            K::ZoneMove => self.fold_zone_move(ev),
            K::Draw => self.fold_draw(ev),
            K::PushSpell => self.fold_push_spell(ev),
            K::Tap => self.fold_tap(ev, true),
            K::Untap => self.fold_tap(ev, false),
            K::MarkDamage => self.fold_damage(ev, true),
            K::ClearDamage => self.fold_damage(ev, false),
            K::GainLife => self.fold_life(ev, true),
            K::LoseLife => self.fold_life(ev, false),
            K::AddCounters => self.fold_counters(ev, true),
            K::RemoveCounters => self.fold_counters(ev, false),
            K::Chance => self.fold_chance(ev),
            K::Shuffle => self.fold_shuffle(ev, payload),
            K::Designate => self.fold_designate(ev, true),
            K::Undesignate => self.fold_designate(ev, false),
            K::SeatLeaves => self.fold_seat_leaves(ev),
            K::Tally => self.fold_tally(ev),
            other => Err(EmitError::Unsupported(other)),
        }
    }
}

/// The kinds `emit` folds today; every other defined kind is
/// [`EmitError::Unsupported`].
pub const FOLDED: u128 = K::ZoneMove.mask()
    | K::Draw.mask()
    | K::PushSpell.mask()
    | K::Tap.mask()
    | K::Untap.mask()
    | K::MarkDamage.mask()
    | K::ClearDamage.mask()
    | K::GainLife.mask()
    | K::LoseLife.mask()
    | K::AddCounters.mask()
    | K::RemoveCounters.mask()
    | K::Chance.mask()
    | K::Shuffle.mask()
    | K::Designate.mask()
    | K::Undesignate.mask()
    | K::SeatLeaves.mask()
    | K::Tally.mask();

// ---------------------------------------------------------------- emit

/// Emits one event (03 "Algorithms", D4): journals the prior bytes of the
/// fields it writes while a mark is open, folds it into the store, bumps the
/// generation of every facet in `WRITES[kind]` and sets them dirty on the
/// slots and seats it wrote, then, under `Full`, appends the row to `log`.
/// `payload` is the transition's staged payload in `Scratch` (a `Shuffle`'s
/// order at offset `c`). Returns the new ObjRef of a zone move, else
/// `ObjRef::NONE`. On an error nothing changed.
pub fn emit<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    payload: &[u16],
) -> Result<ObjRef, EmitError> {
    let kind = ev.event_kind().ok_or(EmitError::Undefined(ev.kind))?;
    let w = WRITES[kind as usize];
    let mut r = g.regions();
    let head = r.mb.head();
    let (obj, t) = match r.fold(kind, ev, payload) {
        Ok(x) => x,
        Err(e) => {
            r.mb.truncate_to(head);
            return Err(e);
        }
    };
    let mut dr = d.regions();
    dr.bump(w);
    if let Some(s) = t.slot {
        dr.set_dirty_slot(s as usize, w);
    }
    let mut seats = t.seats;
    while seats != 0 {
        dr.set_dirty_seat(seats.trailing_zeros() as usize, w);
        seats &= seats - 1;
    }
    if let Some(s) = t.library {
        for &slot in zone::segment(r.order, r.zones, r.index, zone::library(s as usize)) {
            dr.set_dirty_slot(slot as usize, w);
        }
    }
    if J::RECORDS_EVENTS {
        log.append(ev);
    }
    Ok(obj)
}

/// Hands out the next event-batch id from the header's `batch_next` (03
/// "Event batches"; a u16 that wraps). Journalled while a mark is open, so a
/// rollback restores it.
pub fn next_batch<G: EmitStore + ?Sized>(g: &mut G) -> Result<u16, EmitError> {
    let mut r = g.regions();
    let id = *r.batch_next;
    r.save_header(header_at::BATCH_NEXT, 2, id)?;
    *r.batch_next = id.wrapping_add(1);
    Ok(id)
}

/// Emits a staged batch (D4 phase 3): takes one batch id, stamps it on every
/// row, then emits the rows in order. `out[i]` (when `out` is long enough)
/// gets row `i`'s result. An error at row `i` stops there and returns
/// `(i, error)`: rows before it stay emitted, and the transition stops (a
/// capacity stall, or an operand `act` should have dropped).
pub fn emit_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &mut [Event],
    payload: &[u16],
    out: &mut [ObjRef],
) -> Result<u16, (usize, EmitError)> {
    let id = next_batch(g).map_err(|e| (0, e))?;
    for (i, row) in rows.iter_mut().enumerate() {
        row.batch = id;
        let r = emit::<J, L, G>(g, d, log, row, payload).map_err(|e| (i, e))?;
        if let Some(o) = out.get_mut(i) {
            *o = r;
        }
    }
    Ok(id)
}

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

/// Pushes a keep record: final events rollback re-emits (CR 733.1). Ok(false) with no mark open.
pub fn keep<G: EmitStore + ?Sized>(g: &mut G, events: &[Event]) -> Result<bool, CapacityExceeded> {
    let r = g.regions();
    let ev = events.first().map_or(0, |e| e.batch);
    r.mb.push_keep(ev, events)
}

/// Writes prior bytes back into the store and sets dirty what it restored.
struct Restore<'r, 'a, 'd> {
    r: &'r mut Regions<'a>,
    d: &'r mut DerivedRegions<'d>,
    facets: FacetSet,
}

impl Restore<'_, '_, '_> {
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
        true
    }

    fn word(&mut self, pool_id: u16, off: usize, p: &[u8]) -> bool {
        if p.len() != 4 || !off.is_multiple_of(4) {
            return false;
        }
        let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        let (words, f) = match pool_id {
            pool::FREE => (&mut *self.r.free, facet::ZONE),
            pool::COUNTER_FREE => (&mut *self.r.counter_free, facet::COUNTERS),
            pool::LOCKED => (&mut *self.r.locked, facet::CE),
            _ => return false,
        };
        match words.get_mut(off / 4) {
            Some(w) => *w = v,
            None => return false,
        }
        self.facets |= f;
        true
    }
}

impl UndoTarget for Restore<'_, '_, '_> {
    fn restore(&mut self, rec: &UndoRec, p: &[u8]) -> bool {
        let (t, off) = (rec.target as usize, rec.offset as usize);
        match rec.region {
            region::SLOT => {
                if t >= self.r.slots.len() || off + p.len() > SLOT_BYTES {
                    return false;
                }
                let mut b = bytes::slot_to_bytes(&self.r.slots[t]);
                b[off..off + p.len()].copy_from_slice(p);
                self.r.slots[t] = bytes::slot_from_bytes(&b);
                let f = verify::slot_range_facets(off, p.len());
                self.d.set_dirty_slot(t, f);
                self.facets |= f;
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
                let mut b = self.r.header_image();
                b[off..off + p.len()].copy_from_slice(p);
                self.r.set_header_image(&b);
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
            _ => false,
        }
    }
}

/// Rolls back to mark `h` (CR 733.1; 03 "Undo marks", D6): restores every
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
    payload: &[u16],
) -> Result<usize, EmitError> {
    let nkeep = {
        let mut r = g.regions();
        let mut dr = d.regions();
        let full = if J::RECORDS_EVENTS {
            r.mb.full_mark(h)
        } else {
            None
        };
        let mut mb = *r.mb;
        let mut t = Restore {
            r: &mut r,
            d: &mut dr,
            facets: 0,
        };
        let (state, nkeep) = mb.rollback(h, &mut t, keeps).map_err(EmitError::Mark)?;
        let facets = t.facets;
        *r.mb = mb;
        restore_control(r.control, &state);
        dr.bump(facets | facet::CONTROL);
        if let Some(fm) = full {
            log.restore(fm);
        }
        nkeep
    };
    for k in 0..nkeep {
        let ev = *keeps.get(k).ok_or(EmitError::Mark(MarkError::NoMark))?;
        emit::<J, L, G>(g, d, log, &ev, payload)?;
    }
    Ok(nkeep)
}
