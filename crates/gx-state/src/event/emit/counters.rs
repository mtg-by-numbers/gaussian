//! The counter fold: `AddCounters`, `RemoveCounters`.

use super::*;

/// `AddCounters` cause: no effect puts the counters (CR 614.16). They are paid as a cost (CR 118.3),
/// the lore counter of a turn-based action (CR 703.4f) or a result of damage (CR 120.3b, 120.3d).
pub const NOT_BY_EFFECT: u8 = 1;

/// A spill cell found by kind: its predecessor, its index, the cell.
type SpillHit = (u16, u16, CounterCell);

/// The kind that a counter row's operand `c` names.
#[inline(always)]
fn kind_of(c: u32) -> u8 {
    let id = (c & 0xff) as u8;
    // Engine point: a kind from 0xEC up is held as the one below it (wrong, CR 122.1).
    if id >= 0xEC && crate::mutant::on("high-counter-kind-is-the-one-below") {
        return id - 1;
    }
    id
}

impl<B: MarkOps> Regions<'_, B> {
    /// Writes spill cell `ci`'s value `v` (its cell already saved); with
    /// `restamp`, also the next CR 613.7c timestamp, saved first.
    fn put_spill(&mut self, ci: usize, v: u32, restamp: bool, ev: u16) -> Result<(), EmitError> {
        if restamp {
            self.save_header(header_at::NEXT_TS, 4, ev)?;
        }
        let ts = self.header.next_ts;
        if let Some(x) = self.counter_spill.get_mut(ci) {
            x.cell = v;
            if restamp {
                x.stamp = ts;
            }
        }
        if restamp {
            self.header.next_ts = ts.wrapping_add(1);
        }
        Ok(())
    }

    // ------------------------------------------------ counters

    pub(super) fn fold_counters(
        &mut self,
        ev: &Event,
        add: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = if add {
            K::AddCounters
        } else {
            K::RemoveCounters
        };
        let id = kind_of(ev.c());
        let n = ev.c() >> 8;
        // CR 122.1: a counter row names its object in `a`, a seat in `seat`
        // only (`a` is 0 there, and an object ref is never 0); an object row
        // also carries the seat that puts the counters (CR 122.6, 122.6a).
        if ev.a == 0 {
            return self.fold_seat_counter(ev, k, id, n, add);
        }
        if id == 0 {
            return Err(EmitError::BadOperand(k));
        }
        let si = self.live(ev.a)?;
        let Some(sl) = self.slots.get(si) else {
            return Err(EmitError::BadOperand(k));
        };
        // CR 122.1: an ability cannot have counters (`counters_1` carries event amount).
        if sl.stack_source != 0 {
            return Err(EmitError::BadOperand(k));
        }
        let t = Touched {
            slot: Some(si as u16),
            ..Touched::default()
        };
        if n == 0 {
            return Ok((ObjRef::NONE, t));
        }
        // Find the kind: inline cells, then the spill chain.
        let inline = [sl.counters_0, sl.counters_1, sl.counters_2];
        let hit_inline = inline
            .iter()
            .enumerate()
            .find(|&(_, &c)| c & 0xff == id as u32 && c != 0)
            .map(|(i, &c)| (i, c));
        let (hit_spill, last) = self.find_spill(sl.spill, id);
        let bump = |c: u32| -> u32 {
            let have = c >> 8;
            let now = if add {
                (have + n).min(0xFF_FFFF)
            } else {
                have.saturating_sub(n)
            };
            if now == 0 { 0 } else { id as u32 | now << 8 }
        };
        if let Some((i, old)) = hit_inline {
            self.save_slot(si, slot_at::COUNTERS_0 + 4 * i, 4, ev.batch)?;
            let v = bump(old);
            self.set_inline(si, i, v);
            return Ok((ObjRef::NONE, t));
        }
        if let Some((before, c, cur)) = hit_spill {
            let ci = c as usize;
            let v = bump(cur.cell);
            self.save_cell(ci, ev.batch)?;
            if v != 0 {
                // One more keyword counter of a kind already there takes
                // the next timestamp (CR 613.7c); removal keeps it.
                // Engine point: the old stamp is kept.
                let restamp = add
                    && counter::is_keyword(id)
                    && !crate::mutant::on("keyword-counter-keeps-stamp");
                self.put_spill(ci, v, restamp, ev.batch)?;
            } else {
                self.free_spill(si, before, ci, cur.next, ev.batch)?;
            }
            return Ok((ObjRef::NONE, t));
        }
        if !add {
            return Ok((ObjRef::NONE, t));
        }
        let v = id as u32 | n.min(0xFF_FFFF) << 8;
        let keyword = counter::is_keyword(id);
        if let Some(i) = inline.iter().position(|&c| c == 0).filter(|_| !keyword) {
            self.save_slot(si, slot_at::COUNTERS_0 + 4 * i, 4, ev.batch)?;
            self.set_inline(si, i, v);
            return Ok((ObjRef::NONE, t));
        }
        self.append_spill(si, last, v, keyword, ev.batch)?;
        Ok((ObjRef::NONE, t))
    }

    /// Experience and ticket counters (CR 122.1, 107.17) are seat facts, `id` one of them: the new count,
    /// saturating at 16 bits.
    #[cold]
    #[inline(never)]
    fn fold_fact_counter(
        &mut self,
        (s, id): (usize, u8),
        ev: &Event,
        (k, n, add): (K, u32, bool),
    ) -> Result<(ObjRef, Touched), EmitError> {
        let f = self.seat_facts.get(s).ok_or(EmitError::BadOperand(k))?;
        let (fact, had) = match id {
            counter::EXPERIENCE => (crate::facts::id::EXPERIENCE, f.experience),
            _ => (crate::facts::id::TICKETS, f.tickets),
        };
        let n = n.min(u32::from(u16::MAX)) as u16;
        let v = if add {
            had.saturating_add(n)
        } else {
            had.saturating_sub(n)
        };
        let c = u32::from(fact) | u32::from(v) << 8;
        self.seat_fact(s, &ev.with_c(c), true, k)
    }

    /// A seat counter row (poison, rad, energy, experience, tickets): adds or removes `n`,
    /// saturating at the 16-bit field.
    #[inline]
    fn fold_seat_counter(
        &mut self,
        ev: &Event,
        k: K,
        id: u8,
        n: u32,
        add: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let s = self.seat(ev, k)?;
        let off = match id {
            counter::POISON => seat_at::POISON,
            counter::RAD => seat_at::RAD,
            counter::ENERGY => seat_at::ENERGY,
            counter::EXPERIENCE | counter::TICKETS => {
                return self.fold_fact_counter((s, id), ev, (k, n, add));
            }
            _ => return Err(EmitError::BadOperand(k)),
        };
        self.save_seat(s, off, 2, ev.batch)?;
        let seat = self.seats.get_mut(s).ok_or(EmitError::BadOperand(k))?;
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
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    /// Walks the spill chain from `head`: the first cell of kind `id` as
    /// `(its predecessor, its index, the cell)`, and the chain's last cell.
    #[inline]
    fn find_spill(&self, head: u16, id: u8) -> (Option<SpillHit>, u16) {
        let (mut prev, mut cell, mut hit, mut last) = (END, head, None, END);
        let mut steps = 0;
        while cell != END && steps < self.counter_spill.len() {
            let Some(&c) = self.counter_spill.get(cell as usize) else {
                break;
            };
            if hit.is_none() && c.cell & 0xff == id as u32 && c.cell != 0 {
                hit = Some((prev, cell, c));
            }
            last = cell;
            prev = cell;
            cell = c.next;
            steps += 1;
        }
        (hit, last)
    }

    /// Unlinks and frees the emptied spill cell `ci` (after `before`, before
    /// `next`) of slot `si`.
    #[inline]
    fn free_spill(
        &mut self,
        si: usize,
        before: u16,
        ci: usize,
        next: u16,
        ev: u16,
    ) -> Result<(), EmitError> {
        if before == END {
            self.save_slot(si, slot_at::SPILL, 2, ev)?;
        } else {
            self.save_cell(before as usize, ev)?;
        }
        self.save_word(pool::COUNTER_FREE, ci / 32, ev)?;
        self.relink(si, before, next);
        if let Some(d) = self.counter_spill.get_mut(ci) {
            *d = zone::FREE_CELL;
        }
        zone::set_bit(self.counter_free, ci, true);
        Ok(())
    }

    /// Takes a free spill cell for word `v` and links it after `last` in
    /// slot `si`'s chain.
    #[inline]
    fn append_spill(
        &mut self,
        si: usize,
        last: u16,
        v: u32,
        keyword: bool,
        ev: u16,
    ) -> Result<(), EmitError> {
        let cells = self.counter_spill.len();
        let Some(ci) = (0..cells).find(|&i| zone::bit(self.counter_free, i)) else {
            return Err(CapacityExceeded {
                what: Capacity::Counters,
                need: 1,
                free: 0,
            }
            .into());
        };
        // Every save comes before the first write, so a stall on the undo
        // mark leaves the store as it was (all or nothing).
        self.save_cell(ci, ev)?;
        self.save_word(pool::COUNTER_FREE, ci / 32, ev)?;
        if last == END {
            self.save_slot(si, slot_at::SPILL, 2, ev)?;
        } else {
            self.save_cell(last as usize, ev)?;
        }
        if keyword {
            self.save_header(header_at::NEXT_TS, 4, ev)?;
        }
        // A keyword counter takes the next CR 613.7c timestamp (06).
        let stamp = if keyword {
            let ts = self.header.next_ts;
            self.header.next_ts = ts.wrapping_add(1);
            ts
        } else {
            0
        };
        if let Some(d) = self.counter_spill.get_mut(ci) {
            *d = CounterCell {
                cell: v,
                stamp,
                next: END,
                slot: si as u16,
            };
        }
        zone::set_bit(self.counter_free, ci, false);
        self.relink(si, last, ci as u16);
        Ok(())
    }

    /// Writes inline counter word `i` of slot `si`.
    fn set_inline(&mut self, si: usize, i: usize, v: u32) {
        if let Some(s) = self.slots.get_mut(si) {
            match i {
                0 => s.counters_0 = v,
                1 => s.counters_1 = v,
                _ => s.counters_2 = v,
            }
        }
    }

    /// Points the spill link after cell `prev` (slot `si`'s head when `prev`
    /// is `END`) at `to`.
    fn relink(&mut self, si: usize, prev: u16, to: u16) {
        if prev == END {
            if let Some(s) = self.slots.get_mut(si) {
                s.spill = to;
            }
        } else if let Some(c) = self.counter_spill.get_mut(prev as usize) {
            c.next = to;
        }
    }
}
