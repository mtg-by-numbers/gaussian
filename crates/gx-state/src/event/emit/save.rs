//! Journal helpers: save the prior bytes of a field before a fold writes it (D6).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ journal

    /// Journals `prior` as the bytes of data region `REG`. `REG` is a
    /// constant at every call site, so its refusal test (`region::is_data`)
    /// folds away here and `push_data` is then a length test and a copy.
    pub(super) fn save<const REG: u8>(
        &mut self,
        target: u16,
        offset: usize,
        prior: &[u8],
        ev: u16,
    ) -> Result<(), EmitError> {
        if !region::is_data(REG) {
            return Err(CapacityExceeded::record(prior.len()).into());
        }
        let rec = UndoRec {
            region: REG,
            len: 0,
            target,
            offset: offset as u16,
            event: ev,
        };
        self.mb.push_data(rec, prior)?;
        Ok(())
    }

    pub(super) fn save_slot(
        &mut self,
        si: usize,
        off: usize,
        len: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::slot_to_bytes(&self.slots[si]);
        self.save::<{ region::SLOT }>(si as u16, off, &b[off..off + len], ev)
    }

    pub(super) fn save_seat(
        &mut self,
        s: usize,
        off: usize,
        len: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::seat_to_bytes(&self.seats[s]);
        self.save::<{ region::SEAT }>(s as u16, off, &b[off..off + len], ev)
    }

    pub(super) fn save_header(&mut self, off: usize, len: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        // A word field is read alone, not through the whole image (#392).
        if len == 2
            && let Some(w) = self.header_word(off)
        {
            let b = w.to_le_bytes();
            return self.save::<{ region::HEADER }>(0, off, &b, ev);
        }
        if (off, len) == (header_at::NEXT_TS, 4) {
            let b = self.header.next_ts.to_le_bytes();
            return self.save::<{ region::HEADER }>(0, off, &b, ev);
        }
        let b = self.header_image();
        self.save::<{ region::HEADER }>(0, off, &b[off..off + len], ev)
    }

    /// The header's u16 field at byte `off` past the seat fields, if one
    /// starts there: `save_header` and the header restore read and write it
    /// alone (01-header.toml).
    pub(super) fn header_word(&mut self, off: usize) -> Option<&mut u16> {
        let h = &mut *self.header;
        match off {
            header_at::BATCH_NEXT => Some(&mut h.batch_next),
            header_at::SLOT_HIGH => Some(&mut h.slot_high),
            header_at::CE_CLOCK => Some(&mut h.ce_clock),
            header_at::CE_WATCH => Some(&mut h.ce_watch),
            header_at::DAMAGED => Some(&mut h.damaged),
            _ => None,
        }
    }

    pub(super) fn save_word(
        &mut self,
        pool_id: u16,
        word: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = match pool_id {
            pool::FREE => self.free[word],
            pool::COUNTER_FREE => self.counter_free[word],
            pool::SHIELD_FREE => self.shields_free[word],
            pool::TARGETS => self.targets[word].to_u32(),
            pool::TARGETS_FREE => self.targets_free[word],
            pool::CHOICES => self.choices[word],
            pool::CHOICES_FREE => self.choices_free[word],
            _ => self.locked[word],
        };
        self.save::<{ region::POOLS }>(pool_id, 4 * word, &w.to_le_bytes(), ev)
    }

    pub(super) fn save_cell(&mut self, cell: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = bytes::cell_to_bytes(&self.counter_spill[cell]);
        self.save::<{ region::POOLS }>(pool::COUNTER_CELLS, CELL_BYTES * cell, &b, ev)
    }

    pub(super) fn save_tally(&mut self, s: usize, id: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let v = self.history[s][id];
        self.save::<{ region::HISTORY }>(s as u16, 2 * id, &v.to_le_bytes(), ev)
    }
}
