//! Journal helpers: save the prior bytes of a field before a fold writes it (D6).

use super::*;

const _: () = {
    assert!(slot_at::STATUS + 2 == slot_at::DAMAGE);
    assert!(seat_at::COMMANDER - seat_at::MANA_POOL == 64);
    assert!(seat_at::LIFE - seat_at::COMMANDER == 12);
};

/// The record of data region `REG` that `event` `ev` writes at `offset` of `target`.
#[inline(always)]
fn data_rec<const REG: u8>(target: u16, offset: usize, ev: u16) -> UndoRec {
    UndoRec {
        region: REG,
        len: 0,
        target,
        offset: offset as u16,
        event: ev,
    }
}

/// Pushes `prior` bytes of data region `REG` into `mb` without borrowing all of `Regions`.
#[inline]
fn push_region<const REG: u8>(
    mb: &mut impl MarkOps,
    target: u16,
    offset: usize,
    prior: &[u8],
    ev: u16,
) -> Result<(), EmitError> {
    if !region::is_data(REG) {
        return Err(CapacityExceeded::record(prior.len()).into());
    }
    mb.push_data(data_rec::<REG>(target, offset, ev), prior)?;
    Ok(())
}

/// A single-byte `Slot` field at spec byte offset `off`, if one starts there.
#[inline]
fn slot_u8_mut(s: &mut Slot, off: usize) -> Option<&mut u8> {
    use slot_at as at;
    match off {
        at::FACE => Some(&mut s.face),
        at::ZONE => Some(&mut s.zone),
        at::OWNER => Some(&mut s.bits_owner),
        at::KNOWN => Some(&mut s.known),
        at::CAST_AS => Some(&mut s.cast_as),
        at::DOWN => Some(&mut s.down),
        at::CMDR => Some(&mut s.cmdr),
        at::CTL_BASE => Some(&mut s.ctl_base),
        _ => None,
    }
}

/// A 2-byte `Slot` field at spec byte offset `off`, if one starts there.
#[inline]
fn slot_u16_mut(s: &mut Slot, off: usize) -> Option<&mut u16> {
    use slot_at as at;
    match off {
        at::INCARNATION => Some(&mut s.incarnation),
        at::CARD => Some(&mut s.card),
        at::STATUS => Some(&mut s.status),
        at::DAMAGE => Some(&mut s.damage),
        at::SPILL => Some(&mut s.spill),
        at::CAST_X => Some(&mut s.cast_x),
        at::CAST_FLAGS => Some(&mut s.cast_flags),
        at::STACK_ABILITY => Some(&mut s.stack_ability),
        at::TARGETS_AT => Some(&mut s.targets_at),
        at::CHOICE_AT => Some(&mut s.choice_at),
        at::PILE => Some(&mut s.pile),
        at::ORIGIN => Some(&mut s.origin),
        at::ATTACH_HEAD => Some(&mut s.attach_head),
        at::ATTACH_NEXT => Some(&mut s.attach_next),
        _ => None,
    }
}

/// A 4-byte `Slot` field at spec byte offset `off`, if one starts there.
#[inline]
fn slot_u32_mut(s: &mut Slot, off: usize) -> Option<&mut u32> {
    use slot_at as at;
    match off {
        at::TIMESTAMP => Some(&mut s.timestamp),
        at::ATTACHED => Some(&mut s.attached),
        at::STACK_SOURCE => Some(&mut s.stack_source),
        at::COUNTERS_0 => Some(&mut s.counters_0),
        at::COUNTERS_1 => Some(&mut s.counters_1),
        at::COUNTERS_2 => Some(&mut s.counters_2),
        at::BASE => Some(&mut s.base),
        _ => None,
    }
}

/// Value of a 1-byte `Slot` field at spec offset `off`.
#[inline]
fn slot_u8_val(s: &Slot, off: usize) -> Option<u8> {
    use slot_at as at;
    match off {
        at::FACE => Some(s.face),
        at::ZONE => Some(s.zone),
        at::OWNER => Some(s.bits_owner),
        at::KNOWN => Some(s.known),
        at::CAST_AS => Some(s.cast_as),
        at::DOWN => Some(s.down),
        at::CMDR => Some(s.cmdr),
        at::CTL_BASE => Some(s.ctl_base),
        _ => None,
    }
}

/// Value of a 2-byte `Slot` field at spec offset `off`.
#[inline]
fn slot_u16_val(s: &Slot, off: usize) -> Option<u16> {
    use slot_at as at;
    match off {
        at::INCARNATION => Some(s.incarnation),
        at::CARD => Some(s.card),
        at::STATUS => Some(s.status),
        at::DAMAGE => Some(s.damage),
        at::SPILL => Some(s.spill),
        at::CAST_X => Some(s.cast_x),
        at::CAST_FLAGS => Some(s.cast_flags),
        at::STACK_ABILITY => Some(s.stack_ability),
        at::TARGETS_AT => Some(s.targets_at),
        at::CHOICE_AT => Some(s.choice_at),
        at::PILE => Some(s.pile),
        at::ORIGIN => Some(s.origin),
        at::ATTACH_HEAD => Some(s.attach_head),
        at::ATTACH_NEXT => Some(s.attach_next),
        _ => None,
    }
}

/// Value of a 4-byte `Slot` field (or `STATUS` + `DAMAGE` together) at `off`.
#[inline]
fn slot_u32_val(s: &Slot, off: usize) -> Option<u32> {
    use slot_at as at;
    match off {
        at::STATUS => Some(u32::from(s.status) | (u32::from(s.damage) << 16)),
        at::TIMESTAMP => Some(s.timestamp),
        at::ATTACHED => Some(s.attached),
        at::STACK_SOURCE => Some(s.stack_source),
        at::COUNTERS_0 => Some(s.counters_0),
        at::COUNTERS_1 => Some(s.counters_1),
        at::COUNTERS_2 => Some(s.counters_2),
        at::BASE => Some(s.base),
        _ => None,
    }
}

/// Writes `p` into a single `Slot` field (or `STATUS` + `DAMAGE`) at `off`,
/// returning `true` when handled directly without a 64-byte image.
#[inline]
pub(super) fn slot_write_field(s: &mut Slot, off: usize, p: &[u8]) -> bool {
    match *p {
        [b] => {
            if let Some(f) = slot_u8_mut(s, off) {
                *f = b;
                return true;
            }
        }
        [a, b] => {
            if let Some(f) = slot_u16_mut(s, off) {
                *f = u16::from_le_bytes([a, b]);
                return true;
            }
        }
        [a, b, c, d] => {
            let v = u32::from_le_bytes([a, b, c, d]);
            if off == slot_at::STATUS {
                s.status = v as u16;
                s.damage = (v >> 16) as u16;
                return true;
            }
            if let Some(f) = slot_u32_mut(s, off) {
                *f = v;
                return true;
            }
        }
        _ => {}
    }
    false
}

/// Value of a 1-byte `Seat` field at spec offset `off`.
#[inline]
fn seat_u8_val(s: &Seat, off: usize) -> Option<u8> {
    use seat_at as at;
    match off {
        at::SPEED => Some(s.speed),
        at::DESIGNATIONS => Some(s.designations),
        at::FLAGS => Some(s.flags),
        at::TEAM => Some(s.team),
        at::RANGE => Some(s.range),
        at::HAND_MOD => Some(s.hand_mod as u8),
        at::LANDS_PLAYED => Some(s.lands_played),
        at::ADVENTURES => Some(s.adventures),
        _ => None,
    }
}

/// Value of a 2-byte `Seat` field at spec offset `off`.
#[inline]
fn seat_u16_val(s: &Seat, off: usize) -> Option<u16> {
    use seat_at as at;
    match off {
        at::POISON => Some(s.poison),
        at::RAD => Some(s.rad),
        at::ENERGY => Some(s.energy),
        at::LIFE_MOD => Some(s.life_mod as u16),
        _ => None,
    }
}

/// Writes `p` into a single `Seat` field (or slice within `mana_pool` /
/// `commander`) at `off`, returning `true` when handled directly without a
/// 96-byte image.
#[inline]
pub(super) fn seat_write_field(s: &mut Seat, off: usize, p: &[u8]) -> bool {
    use seat_at as at;
    if let Some(rel) = off.checked_sub(at::MANA_POOL)
        && let Some(end) = rel.checked_add(p.len())
        && let Some(dst) = s.mana_pool.get_mut(rel..end)
    {
        dst.copy_from_slice(p);
        return true;
    }
    if let Some(rel) = off.checked_sub(at::COMMANDER)
        && let Some(end) = rel.checked_add(p.len())
        && let Some(dst) = s.commander.get_mut(rel..end)
    {
        dst.copy_from_slice(p);
        return true;
    }
    match *p {
        [b] => seat_write_u8(s, off, b),
        [a, b] => seat_write_u16(s, off, u16::from_le_bytes([a, b])),
        [a, b, c, d] if off == at::LIFE => {
            s.life = i32::from_le_bytes([a, b, c, d]);
            true
        }
        _ => false,
    }
}

#[inline]
fn seat_write_u8(s: &mut Seat, off: usize, v: u8) -> bool {
    use seat_at as at;
    match off {
        at::SPEED => s.speed = v,
        at::DESIGNATIONS => s.designations = v,
        at::FLAGS => s.flags = v,
        at::TEAM => s.team = v,
        at::RANGE => s.range = v,
        at::HAND_MOD => s.hand_mod = v as i8,
        at::LANDS_PLAYED => s.lands_played = v,
        at::ADVENTURES => s.adventures = v,
        _ => return false,
    }
    true
}

#[inline]
fn seat_write_u16(s: &mut Seat, off: usize, v: u16) -> bool {
    use seat_at as at;
    match off {
        at::POISON => s.poison = v,
        at::RAD => s.rad = v,
        at::ENERGY => s.energy = v,
        at::LIFE_MOD => s.life_mod = v as i16,
        _ => return false,
    }
    true
}

#[inline(never)]
fn save_slot_range<B: MarkOps>(
    mb: &mut B,
    sl: &Slot,
    si: u16,
    off: usize,
    len: usize,
    ev: u16,
) -> Result<(), EmitError> {
    let b = bytes::slot_to_bytes(sl);
    let prior = off
        .checked_add(len)
        .and_then(|end| b.get(off..end))
        .ok_or(CapacityExceeded::record(len))?;
    push_region::<{ region::SLOT }>(mb, si, off, prior, ev)
}

#[inline(never)]
fn save_seat_range<B: MarkOps>(
    mb: &mut B,
    sl: &Seat,
    s: u16,
    off: usize,
    len: usize,
    ev: u16,
) -> Result<(), EmitError> {
    let b = bytes::seat_to_bytes(sl);
    let prior = off
        .checked_add(len)
        .and_then(|end| b.get(off..end))
        .ok_or(CapacityExceeded::record(len))?;
    push_region::<{ region::SEAT }>(mb, s, off, prior, ev)
}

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
        push_region::<REG>(self.mb, target, offset, prior, ev)
    }

    /// [`Self::save`] of a whole row, whose length its type gives.
    #[inline]
    pub(super) fn save_image<const REG: u8, const N: usize>(
        &mut self,
        target: u16,
        offset: usize,
        prior: &[u8; N],
        ev: u16,
    ) -> Result<(), EmitError> {
        const { assert!(region::is_data(REG)) };
        self.mb
            .push_image(data_rec::<REG>(target, offset, ev), prior)?;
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
        match len {
            1 => {
                if let Some(v) = slot_u8_val(sl, off) {
                    return push_region::<{ region::SLOT }>(self.mb, si as u16, off, &[v], ev);
                }
            }
            2 => {
                if let Some(v) = slot_u16_val(sl, off) {
                    return push_region::<{ region::SLOT }>(
                        self.mb,
                        si as u16,
                        off,
                        &v.to_le_bytes(),
                        ev,
                    );
                }
            }
            4 => {
                if let Some(v) = slot_u32_val(sl, off) {
                    return push_region::<{ region::SLOT }>(
                        self.mb,
                        si as u16,
                        off,
                        &v.to_le_bytes(),
                        ev,
                    );
                }
            }
            _ => {}
        }
        save_slot_range(self.mb, sl, si as u16, off, len, ev)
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
        if let Some(rel) = off.checked_sub(seat_at::MANA_POOL)
            && let Some(end) = rel.checked_add(len)
            && let Some(prior) = sl.mana_pool.get(rel..end)
        {
            return push_region::<{ region::SEAT }>(self.mb, s as u16, off, prior, ev);
        }
        if let Some(rel) = off.checked_sub(seat_at::COMMANDER)
            && let Some(end) = rel.checked_add(len)
            && let Some(prior) = sl.commander.get(rel..end)
        {
            return push_region::<{ region::SEAT }>(self.mb, s as u16, off, prior, ev);
        }
        match len {
            1 => {
                if let Some(v) = seat_u8_val(sl, off) {
                    return push_region::<{ region::SEAT }>(self.mb, s as u16, off, &[v], ev);
                }
            }
            2 => {
                if let Some(v) = seat_u16_val(sl, off) {
                    return push_region::<{ region::SEAT }>(
                        self.mb,
                        s as u16,
                        off,
                        &v.to_le_bytes(),
                        ev,
                    );
                }
            }
            4 if off == seat_at::LIFE => {
                return push_region::<{ region::SEAT }>(
                    self.mb,
                    s as u16,
                    off,
                    &sl.life.to_le_bytes(),
                    ev,
                );
            }
            _ => {}
        }
        save_seat_range(self.mb, sl, s as u16, off, len, ev)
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

    /// The whole header as its 64 bytes (01-header.toml). Every field is here:
    /// one left out would be saved as zero and never put back by a rollback
    /// (`the_header_image_carries_every_field`).
    pub(super) fn header_image(&self) -> [u8; header_at::END] {
        let mut b = [0u8; header_at::END];
        let h = &*self.header;
        b[0..8].copy_from_slice(&h.seat_fields);
        b[8..40].copy_from_slice(&h.rng);
        b[40..44].copy_from_slice(&h.next_ts.to_le_bytes());
        b[44..46].copy_from_slice(&h.batch_next.to_le_bytes());
        b[46..52].copy_from_slice(&[
            h.spells_prev_active,
            h.spells_prev_max,
            h.day_night,
            h.options,
            h.planar_ctl,
            h.nest_depth,
        ]);
        b[52..54].copy_from_slice(&h.markers.to_le_bytes());
        b[54..56].copy_from_slice(&h.marker_drop.to_le_bytes());
        b[56..58].copy_from_slice(&h.slot_high.to_le_bytes());
        b[58..60].copy_from_slice(&h.ce_clock.to_le_bytes());
        b[60..62].copy_from_slice(&h.ce_watch.to_le_bytes());
        b[62..64].copy_from_slice(&h.damaged.to_le_bytes());
        b
    }

    /// Writes the whole header from [`Self::header_image`]'s bytes.
    pub(super) fn set_header_image(&mut self, b: &[u8; header_at::END]) {
        let h = &mut *self.header;
        h.seat_fields.copy_from_slice(&b[0..8]);
        h.rng.copy_from_slice(&b[8..40]);
        h.next_ts = u32::from_le_bytes([b[40], b[41], b[42], b[43]]);
        h.batch_next = u16::from_le_bytes([b[44], b[45]]);
        (h.spells_prev_active, h.spells_prev_max) = (b[46], b[47]);
        (h.day_night, h.options) = (b[48], b[49]);
        (h.planar_ctl, h.nest_depth) = (b[50], b[51]);
        h.markers = u16::from_le_bytes([b[52], b[53]]);
        h.marker_drop = u16::from_le_bytes([b[54], b[55]]);
        h.slot_high = u16::from_le_bytes([b[56], b[57]]);
        h.ce_clock = u16::from_le_bytes([b[58], b[59]]);
        h.ce_watch = u16::from_le_bytes([b[60], b[61]]);
        h.damaged = u16::from_le_bytes([b[62], b[63]]);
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
