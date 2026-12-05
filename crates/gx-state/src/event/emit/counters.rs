//! The counter fold: `AddCounters`, `RemoveCounters`.

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// Writes spill cell `ci`'s value `v` (its cell already saved); with
    /// `restamp`, also the next CR 613.7c timestamp (F30), saved first.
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
        let id = (ev.c() & 0xff) as u8;
        let n = ev.c() >> 8;
        // CR 122.1: a counter row names its object in `a`, a seat in `seat`
        // only (`a` is 0 there, and an object ref is never 0); an object row
        // also carries the seat that puts the counters (CR 122.6, 122.6a).
        if ev.a == 0 {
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
        // CR 122.1: an ability cannot have counters (`counters_1` carries event amount).
        if self.slots[si].stack_source != 0 {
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
                // One more keyword counter of a kind already there takes
                // the next timestamp (CR 613.7c; F30); removal keeps it.
                // Engine point: the old stamp is kept.
                let restamp = add
                    && id >= counter::KEYWORD_FROM
                    && !crate::mutant::on("keyword-counter-keeps-stamp");
                self.put_spill(ci, v, restamp, ev.batch)?;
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
        let keyword = id >= counter::KEYWORD_FROM;
        if let Some(i) = inline.iter().position(|&c| c == 0).filter(|_| !keyword) {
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
        // Every save comes before the first write, so a stall on the undo
        // mark leaves the store as it was (all or nothing, REVIEW-main F4).
        self.save_cell(ci, ev.batch)?;
        self.save_word(pool::COUNTER_FREE, ci / 32, ev.batch)?;
        if last == END {
            self.save_slot(si, slot_at::SPILL, 2, ev.batch)?;
        } else {
            self.save_cell(last as usize, ev.batch)?;
        }
        if keyword {
            self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        }
        // A keyword counter takes the next CR 613.7c timestamp (06).
        let stamp = if keyword {
            let ts = self.header.next_ts;
            self.header.next_ts = ts.wrapping_add(1);
            ts
        } else {
            0
        };
        self.counter_spill[ci] = CounterCell {
            cell: v,
            stamp,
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
}
