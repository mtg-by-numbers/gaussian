//! Random folds: `Chance`, `Shuffle` (03 "Randomness").

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ randomness

    pub(super) fn generator(&self) -> Result<Xoshiro256, EmitError> {
        Xoshiro256::from_bytes(&self.header.rng).ok_or(EmitError::Unseeded)
    }

    pub(super) fn fold_chance(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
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
            self.header.rng = r.state.to_bytes();
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    pub(super) fn fold_shuffle(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Shuffle;
        let s = self.seat(ev, k)?;
        let source = SourceFlag::from_u8(ev.flags()).ok_or(EmitError::BadOperand(k))?;
        let lib = zone::library(s);
        let h = zone::header_of(self.index, lib).ok_or(EmitError::BadOperand(k))?;
        let zh = self.zones.get(h).ok_or(EmitError::BadOperand(k))?;
        let (start, len) = (zh.start as usize, zh.len as usize);
        if len > MAX_SHUFFLE {
            return Err(EmitError::BadOperand(k));
        }
        let at = ev.c() as usize;
        let staged = payload.get(at..at + len);
        let mut order = [0u16; MAX_SHUFFLE];
        let order = order.get_mut(..len).ok_or(EmitError::BadOperand(k))?;
        let mut next = None;
        if source == SourceFlag::Rng {
            let mut r = Rng::new(self.generator()?);
            r.shuffle(order).map_err(|_| EmitError::BadOperand(k))?;
            if let Some(st) = staged
                && len > 0
                && st != &*order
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
        if (0..len).any(|p| {
            lib_slot(self.slots, self.order, start + p).is_some_and(|x| x.incarnation == u16::MAX)
        }) {
            return Err(super::moves::incarnation_wrap());
        }
        // A library holds only its owner's cards, controlled by that owner
        // (CR 400.3, 108.4a), so owner and controller stay put and the fold
        // writes neither (WRITES[Shuffle]); a store that breaks this is refused.
        let own = (s as u8) | (s as u8) << 4;
        if (0..len).any(|p| {
            lib_slot(self.slots, self.order, start + p).is_some_and(|x| x.bits_owner != own)
        }) {
            return Err(EmitError::BadOperand(k));
        }
        if next.is_some() {
            self.save_header(header_at::RNG, 32, ev.batch)?;
        }
        // What an object is (a token, a copy: its status bits and `base`,
        // D20, CR 111.7) moves with the card; a library of cards only (the
        // common case) has none, so those bytes are journalled only when
        // one position holds a token or a copy.
        let made = (0..len).any(|p| {
            lib_slot(self.slots, self.order, start + p).is_some_and(|x| x.status & MADE != 0)
        });
        for p in 0..len {
            let si = order_slot(self.order, start + p);
            self.save_slot(si, 0, slot_at::STATUS, ev.batch)?;
            // A shuffle hides a revealed card (CR 401.5): its status word is
            // journalled only when it changes, so the common shuffle's
            // records keep 01's size.
            if made
                || self
                    .slots
                    .get(si)
                    .is_some_and(|x| x.status & status::REVEALED != 0)
            {
                self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
            }
            if made {
                self.save_slot(si, slot_at::BASE, 4, ev.batch)?;
            }
            self.save_slot(si, slot_at::ORIGIN, 3, ev.batch)?;
        }
        self.permute_library(start, order);
        if let Some(st) = next {
            self.header.rng = st.to_bytes();
        }
        let swept = self.follow_shuffle((start, len), order, ev.batch)?;
        Ok((
            ObjRef::NONE,
            Touched {
                library: Some(s as u8),
                swept,
                ..Touched::default()
            },
        ))
    }

    /// Gathers the library's physical slices (D20), then writes position `p`
    /// from `order[p]`: each slot becomes a new object (CR 400.7).
    fn permute_library(&mut self, start: usize, order: &[u16]) {
        let mut phys = [(0u16, 0u8, 0u16, 0u8, 0u16, 0u32); MAX_SHUFFLE];
        for (p, ph) in phys.iter_mut().enumerate().take(order.len()) {
            if let Some(sl) = lib_slot(self.slots, self.order, start + p) {
                *ph = (
                    sl.card,
                    sl.face,
                    sl.origin,
                    sl.cmdr,
                    sl.status & MADE,
                    sl.base,
                );
            }
        }
        for (p, &o) in order.iter().enumerate() {
            let Some(&(card, face, origin, cmdr, what, base)) = phys.get(o as usize) else {
                continue;
            };
            let Some(sl) = self.slots.get_mut(order_slot(self.order, start + p)) else {
                continue;
            };
            sl.card = card;
            sl.face = face;
            sl.origin = origin;
            sl.cmdr = (sl.cmdr & !3) | (cmdr & 3);
            sl.status = (sl.status & !MADE) | what;
            sl.base = base;
            sl.status &= !status::REVEALED;
            // Engine point (CR 701.20d): wrong, a shuffle keeps each slot's
            // object and the seats it was revealed to.
            if crate::mutant::on("shuffle-keeps-reveal") {
                continue;
            }
            sl.incarnation = zone::next_incarnation(sl.incarnation);
            sl.known = 0;
        }
    }
}

/// The slot at order entry `at`; one no slot has when `at` is past the array.
fn order_slot(order: &[u16], at: usize) -> usize {
    order.get(at).map_or(usize::MAX, |&s| s as usize)
}

/// The slot record at order entry `at`.
fn lib_slot<'s>(slots: &'s [Slot], order: &[u16], at: usize) -> Option<&'s Slot> {
    slots.get(order_slot(order, at))
}

/// The status bits that say what an object is (a token, a copy; D20): they
/// travel with the card through a shuffle.
const MADE: u16 = status::TOKEN | status::COPY;
