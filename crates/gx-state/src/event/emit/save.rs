//! Journal helpers: save the prior bytes of a field before a fold writes it (D6).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ journal

    /// Journals `prior` as the bytes of data region `REG`. `REG` is a
    /// constant at every call site, so its refusal test (`region::is_data`)
    /// folds away here and `push_data` is then a length test and a copy.
    #[inline]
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

    #[inline]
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
        let sl = self.slots.get(si).ok_or(MoveError::BadSlot)?;
        let b = bytes::slot_to_bytes(sl);
        let prior = b.get(off..off + len).ok_or(CapacityExceeded::record(len))?;
        self.save::<{ region::SLOT }>(si as u16, off, prior, ev)
    }

    #[inline]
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
        let sl = self.seats.get(s).ok_or(MoveError::BadSeat)?;
        let b = bytes::seat_to_bytes(sl);
        let prior = b.get(off..off + len).ok_or(CapacityExceeded::record(len))?;
        self.save::<{ region::SEAT }>(s as u16, off, prior, ev)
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
        // The seat fields are the image's first eight bytes: a range inside
        // them is read alone too.
        let seat_fields = self.header.seat_fields;
        if let Some(b) = off
            .checked_add(len)
            .and_then(|end| seat_fields.get(off..end))
        {
            return self.save::<{ region::HEADER }>(0, off, b, ev);
        }
        if (off, len) == (header_at::NEXT_TS, 4) {
            let b = self.header.next_ts.to_le_bytes();
            return self.save::<{ region::HEADER }>(0, off, &b, ev);
        }
        let b = self.header_image();
        let prior = b.get(off..off + len).ok_or(CapacityExceeded::record(len))?;
        self.save::<{ region::HEADER }>(0, off, prior, ev)
    }
}

impl<B> Regions<'_, B> {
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

    /// Writes `p` at header byte `off` in place, exactly as
    /// [`Self::set_header_image`] would over the whole image with `p` copied
    /// in: one whole field alone, any other range through the image (a
    /// rollback's header record, #354).
    pub(super) fn header_write(&mut self, off: usize, p: &[u8]) {
        if let (Ok(v), Some(w)) = (<[u8; 2]>::try_from(p), self.header_word(off)) {
            *w = u16::from_le_bytes(v);
            return;
        }
        if off == header_at::RNG && p.len() == self.header.rng.len() {
            self.header.rng.copy_from_slice(p);
            return;
        }
        match p {
            &[a, b, c, d] if off == header_at::NEXT_TS => {
                self.header.next_ts = u32::from_le_bytes([a, b, c, d]);
            }
            _ => {
                let mut b = self.header_image();
                if let Some(dst) = b.get_mut(off..off + p.len()) {
                    dst.copy_from_slice(p);
                }
                self.set_header_image(&b);
            }
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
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
            pool::FREE => self.free.get(word).copied(),
            pool::COUNTER_FREE => self.counter_free.get(word).copied(),
            pool::SHIELD_FREE => self.shields_free.get(word).copied(),
            pool::TARGETS => self.targets.get(word).map(|t| t.to_u32()),
            pool::TARGETS_FREE => self.targets_free.get(word).copied(),
            pool::CHOICES => self.choices.get(word).copied(),
            pool::CHOICES_FREE => self.choices_free.get(word).copied(),
            _ => self.locked.get(word).copied(),
        };
        let w = w.ok_or(CapacityExceeded {
            what: Capacity::Pool,
            need: word as u32 + 1,
            free: 0,
        })?;
        self.save::<{ region::POOLS }>(pool_id, 4 * word, &w.to_le_bytes(), ev)
    }

    pub(super) fn save_cell(&mut self, cell: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let c = self.counter_spill.get(cell).ok_or(CapacityExceeded {
            what: Capacity::Counters,
            need: cell as u32 + 1,
            free: 0,
        })?;
        let b = bytes::cell_to_bytes(c);
        self.save::<{ region::POOLS }>(pool::COUNTER_CELLS, CELL_BYTES * cell, &b, ev)
    }

    pub(super) fn save_tally(&mut self, s: usize, id: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let v = *self
            .history
            .get(s)
            .and_then(|h| h.get(id))
            .ok_or(EmitError::BadOperand(K::Tally))?;
        self.save::<{ region::HISTORY }>(s as u16, 2 * id, &v.to_le_bytes(), ev)
    }
}
