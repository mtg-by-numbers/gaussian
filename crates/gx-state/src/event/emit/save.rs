//! Journal helpers: save the prior bytes of a field before a fold writes it (D6).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ journal

    pub(super) fn save(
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
        self.save(region::SLOT, si as u16, off, &b[off..off + len], ev)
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
        self.save(region::SEAT, s as u16, off, &b[off..off + len], ev)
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
            return self.save(region::HEADER, 0, off, &b, ev);
        }
        if (off, len) == (header_at::NEXT_TS, 4) {
            let b = self.next_ts.to_le_bytes();
            return self.save(region::HEADER, 0, off, &b, ev);
        }
        let b = self.header_image();
        self.save(region::HEADER, 0, off, &b[off..off + len], ev)
    }

    /// The header's u16 field at byte `off` past the seat fields, if one
    /// starts there: `save_header` and the header restore read and write it
    /// alone (01-header.toml).
    pub(super) fn header_word(&mut self, off: usize) -> Option<&mut u16> {
        let [clock, watch] = &mut self.ce_live;
        match off {
            header_at::BATCH_NEXT => Some(&mut *self.batch_next),
            header_at::SLOT_HIGH => Some(&mut *self.slot_high),
            header_at::CE_CLOCK => Some(&mut **clock),
            header_at::CE_WATCH => Some(&mut **watch),
            header_at::DAMAGED => Some(&mut *self.damaged),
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
        self.save(region::POOLS, pool_id, 4 * word, &w.to_le_bytes(), ev)
    }

    pub(super) fn save_cell(&mut self, cell: usize, ev: u16) -> Result<(), EmitError> {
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

    pub(super) fn save_tally(&mut self, s: usize, id: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let v = self.history[s][id];
        self.save(region::HISTORY, s as u16, 2 * id, &v.to_le_bytes(), ev)
    }
}
