//! Casting folds: `AddMana`, `SpendMana`, `StackWord`, `CastCommitted`
//! (05 "Data", "Algorithms"; CR 106, 601.2c, 601.2h, 601.2i).
//!
//! A mana pool is 12 unit cells and 4 rider cells (05-mana-pool.toml). A
//! cell is a little-endian u32: restriction class (bits 0 to 7), type (8 to
//! 11), attributes (12 to 15) and count (16 to 31); a zero count is an
//! empty cell. A mana word (`AddMana`, `SpendMana` operand `c`) is a unit key
//! (the cell's low 16 bits) and a count in bits 16 to 23. The key travels
//! unchanged from `AddMana` to `SpendMana` (05 "Invariants").

use super::*;

/// Mana words and pool cells (05 "Mana units").
pub mod mana {
    /// Unit cells in one pool (05-mana-pool.toml `cells`).
    pub const CELLS: usize = 12;
    /// The type nibble of mana of no type: `AddMana` adds nothing (CR 106.5).
    pub const NO_TYPE: u8 = 0x0f;
    /// A mana word's type nibble meaning "the colour the source chose as it
    /// entered" (CR 607.2, 106.1). It is never stored in a pool: `ADD_MANA`
    /// resolves it to the mark's colour when the op runs, and a source with no
    /// mark adds nothing (CR 106.5).
    pub const CHOSEN: u8 = 7;
    /// Mana types in pip order: W, U, B, R, G, C (CR 106.1).
    pub const TYPES: usize = 6;
    /// Attribute bit: the unit may pay `{S}` (CR 107.4h, 106.3).
    pub const SNOW: u8 = 1;
    /// Attribute bit: the unit may pay generic pips (clear for mana that
    /// "can't be spent to pay generic mana costs", CR 106.6). Mana of a chosen type always
    /// may ([`generic`]): there the clear bit says the unit is of a row ([`typed_row`]).
    pub const GENERIC: u8 = 2;
    /// Attribute bit: the class byte is the rank, 1 to 126, of a creature type
    /// among the program's creature types (`Program::creature_rank`), not a
    /// restriction class: the unit pays only a creature spell of that type
    /// (CR 106.6, 205.3m). In a mana word of a program's constants the class
    /// byte 1 is a placeholder `ADD_MANA` replaces with the rank of the type
    /// the source chose as it entered (CR 607.2d); of a source with no
    /// choice it pays for nothing.
    pub const OF_TYPE: u8 = 4;
    /// Attribute bit, with [`OF_TYPE`]: the unit also pays an ability of a
    /// creature of that type (CR 106.6, 602.2b).
    pub const OF_TYPE_ABILITY: u8 = 8;
    /// Whether attribute nibble `attr` marks mana limited to a creature type its
    /// source chose: [`OF_TYPE`], or [`OF_TYPE_ABILITY`] alone, the unit that
    /// pays a creature spell of the type and an ability of a creature source of
    /// it in any zone (CR 106.6, 109.2c, 602.2b).
    pub const fn of_type(attr: u8) -> bool {
        attr & (OF_TYPE | OF_TYPE_ABILITY) != 0
    }
    /// Whether a unit with attribute nibble `attr` may pay generic pips (CR 601.2h).
    #[inline]
    pub const fn generic(attr: u8) -> bool {
        attr & (GENERIC | OF_TYPE | OF_TYPE_ABILITY) != 0
    }
    /// The row of `Program::typed_mana`, 0 to 2, whose words say what a unit of a chosen type is
    /// for (CR 106.6); `None` for one that its attributes say.
    pub const fn typed_row(attr: u8) -> Option<u8> {
        match attr & GENERIC == 0 && of_type(attr) {
            true => Some((attr >> 2) - 1),
            false => None,
        }
    }
    /// The most creature types a program with [`OF_TYPE`] mana may have.
    pub const MAX_RANK: u8 = 127;

    /// A unit key from its restriction class, type and attributes.
    pub const fn key(class: u8, ty: u8, attr: u8) -> u16 {
        class as u16 | ((ty & 0x0f) as u16) << 8 | ((attr & 0x0f) as u16) << 12
    }
    /// A mana word: `n` units of `key` (n at most 255 per event).
    pub const fn word(key: u16, n: u8) -> u32 {
        key as u32 | (n as u32) << 16
    }
    /// The key of a cell or a word.
    pub const fn key_of(v: u32) -> u16 {
        v as u16
    }
    /// The type nibble of a key.
    pub const fn ty(key: u16) -> u8 {
        (key >> 8) as u8 & 0x0f
    }
    /// The attribute nibble of a key.
    pub const fn attr(key: u16) -> u8 {
        (key >> 12) as u8
    }
    /// The restriction class of a key (0: unrestricted).
    pub const fn class(key: u16) -> u8 {
        key as u8
    }
    /// Pool cell `i` of a 64-byte pool image.
    pub fn cell(pool: &[u8; 64], i: usize) -> u32 {
        match pool.get(4 * i..4 * i + 4) {
            Some(&[a, b, c, d]) => u32::from_le_bytes([a, b, c, d]),
            _ => 0,
        }
    }
    /// The count of a cell.
    pub const fn count(cell: u32) -> u16 {
        (cell >> 16) as u16
    }
}

/// `StackWord` operand `c` (05 "Divide at cast", 02 "Code impact").
pub mod stack_word {
    /// Pool bits 20 to 23: the targets pool.
    pub const TARGETS: u32 = 0;
    /// A targets-run entry no target was written to: not chosen yet, an
    /// "up to" target left unchosen, or a target of a mode not chosen (CR
    /// 601.2c, 700.2). An ObjRef whose slot no layout holds, so it never
    /// resolves and is never a seat; seat 0 is the all-zero word.
    pub const UNCHOSEN: u32 = u32::MAX;
    pub use super::super::choice::{CHOICES, FLAGS, KICK_MASK, X, run_words, share_at};
    /// In word 0 of a spell's choice run: the word is no choice but what was so as the spell was
    /// cast (CR 601.2i), bit 0 if it held and bit 1 if it did not. A copy was not cast, so for it
    /// it did not hold (CR 707.10). A spell with modes has fewer than 30, so its word never has it.
    pub const AS_CAST: u32 = 1 << 30;
    /// The answers beside [`AS_CAST`]: it held, it did not.
    pub const HELD: u32 = 1;
    /// See [`HELD`].
    pub const NOT_HELD: u32 = 2;
    /// Bit 16: free the object's run (the object is leaving the stack).
    pub const RELEASE: u32 = 1 << 16;
    /// The `c` of a write of entry `index` of a run of `count` in `pool`.
    pub const fn c(pool: u32, index: u8, count: u8) -> u32 {
        index as u32 | (count as u32) << 8 | pool << 20
    }
    // The run word: a slot's `targets_at` and `choice_at`, a pending trigger's
    // `group_at` and the group word of an ability's `choices`. [`at`] alone
    // writes it and [`run`] alone reads it; the word itself says its form.
    //
    //   short, 1 to 32 entries:   bits 0 to 10 first + 1 (0: no run), 11 to 15 count - 1
    //   long, 33 to 512 entries:  bit 10 set, bits 0 to 5 first / 16,
    //                             bits 6 to 9 and 11 to 15 count - 1, low bits first
    //
    //   lone, one event object:   bits 10 and 13 to 15 set, bits 0 to 9 the entry of the
    //                             targets pool, bit 11 `GROUP_LKI_BIT`, bit 12 `GROUP_NAMED_BIT`
    //
    // The lone form is no run: [`run`] gives none for it. Only the `choice_at` of a triggered
    // ability has it, in place of a choice run that would hold its group word alone ([`lone`]
    // writes it, [`lone_of`] alone reads it, and `ability_group` answers for both forms).
    //
    // No pool has 1,023 entries, so no short word has bit 10 set. A trigger's
    // event group ([`MAX_GROUP`]) and an object's targets ([`MAX_TARGETS`]) take
    // the long form; a choice run holds [`MAX_RUN`] entries at most.
    /// Bits of a short run word that hold the run's first entry + 1; the bits
    /// above hold its count - 1.
    pub const FIRST_BITS: u32 = 11;
    /// The most entries of a short run (5 bits of count), and the most words of
    /// a choice run; more is a capacity stall.
    pub const MAX_RUN: usize = 1 << (16 - FIRST_BITS);
    /// The most entries of an object's targets run (8 bits of count in [`c`]);
    /// more is a capacity stall.
    pub const MAX_TARGETS: usize = 255;
    /// The most members of a trigger's event group, the whole pool at four
    /// seats; more is a capacity stall.
    pub const MAX_GROUP: usize = 320;
    /// The bit of a run word that says a long run.
    const LONG: u16 = 1 << (FIRST_BITS - 1);
    /// A long run starts at a multiple of this.
    pub const LONG_STEP: usize = 16;
    // The targets pool (S/2 entries) and the choices pool (S/4), at most seats.
    const _: () = assert!(crate::store::n8::S / 2 < LONG as usize);
    const _: () = assert!(crate::store::n8::S / 4 < LONG as usize);
    const _: () = assert!(crate::store::n8::S / 2 <= 64 * LONG_STEP && MAX_GROUP <= 512);
    /// The run word of a run at `first` of `count` entries, 1 to [`MAX_GROUP`]; a
    /// run of more than [`MAX_RUN`] starts at a multiple of [`LONG_STEP`].
    pub const fn at(first: usize, count: usize) -> u16 {
        if count > MAX_RUN {
            let n = count as u16 - 1;
            return LONG | (first / LONG_STEP) as u16 | (n & 15) << 6 | (n >> 4) << FIRST_BITS;
        }
        ((first + 1) as u32 | ((count as u32 - 1) << FIRST_BITS)) as u16
    }
    /// The bits every lone word has: a long run with them would have 449 entries or more.
    const LONE: u16 = LONG | 7 << 13;
    /// The bits of a lone word that hold its entry of the targets pool.
    const LONE_ENTRY: u16 = LONG - 1;
    const LONE_LKI: u16 = 1 << 11;
    const LONE_NAMED: u16 = 1 << 12;
    // Every targets pool (S/2 entries) fits the entry bits, at two, four and eight seats, and
    // no run that can exist reads as a lone word: neither the longest group nor the most targets.
    const _: () = {
        use crate::store::{n2, n4, n8};
        let entries = LONE_ENTRY as usize + 1;
        assert!(n2::S / 2 <= entries);
        assert!(n4::S / 2 <= entries);
        assert!(n8::S / 2 <= entries);
        assert!(MAX_GROUP <= 448 && MAX_TARGETS <= 448);
        assert!(at(0, MAX_GROUP) & LONE != LONE && lone(0, false, false) != 0);
        let mut n = MAX_RUN + 1;
        while n <= MAX_GROUP {
            assert!(at(LONE_ENTRY as usize & !(LONG_STEP - 1), n) & LONE != LONE);
            n += 1;
        }
        let mut e = 0;
        while e < entries {
            let w = lone(e, e % 2 == 0, e % 3 == 0);
            assert!(run(w).is_none());
            assert!(
                matches!(lone_of(w), Some((x, l, m)) if x == e && l == (e % 2 == 0) && m == (e % 3 == 0))
            );
            // A short word never reads as a lone one, nor does no run at all.
            assert!(lone_of(at(e % 1022, 1 + e % MAX_RUN)).is_none() && lone_of(0).is_none());
            e += 1;
        }
    };
    /// The `choice_at` of a triggered ability whose event group is entry `entry` of the targets
    /// pool and nothing else: `lki` as [`super::super::triggers::GROUP_LKI_BIT`], `named` as
    /// `GROUP_NAMED_BIT`.
    pub const fn lone(entry: usize, lki: bool, named: bool) -> u16 {
        let flags = if lki { LONE_LKI } else { 0 } | if named { LONE_NAMED } else { 0 };
        LONE | flags | entry as u16
    }
    /// The entry of the targets pool and the two flags of a [`lone`] word, none for a run.
    pub const fn lone_of(at: u16) -> Option<(usize, bool, bool)> {
        if at & LONE != LONE {
            return None;
        }
        let (lki, named) = (at & LONE_LKI != 0, at & LONE_NAMED != 0);
        Some(((at & LONE_ENTRY) as usize, lki, named))
    }
    #[cold]
    const fn long_run(at: u16) -> Option<(usize, usize)> {
        if at & LONE == LONE {
            return None;
        }
        let n = (at >> 6 & 15) | (at >> FIRST_BITS) << 4;
        Some(((at & 63) as usize * LONG_STEP, n as usize + 1))
    }
    /// The run a run word names: its first entry and count; none for 0 and for a [`lone`] word.
    pub const fn run(at: u16) -> Option<(usize, usize)> {
        if at & LONG != 0 {
            return long_run(at);
        }
        let first = (at as u32 & ((1 << FIRST_BITS) - 1)) as usize;
        if first == 0 {
            None
        } else {
            Some((first - 1, (at as usize >> FIRST_BITS) + 1))
        }
    }
}

/// What a stack object's release frees: its targets run and its choice run
/// (each saved first, written after; all or nothing).
#[derive(Clone, Copy, Debug)]
pub(super) struct Release {
    targets: Option<(usize, usize)>,
    choices: Option<(usize, usize)>,
}

impl<B: MarkOps> Regions<'_, B> {
    #[inline]
    fn pool_cell(&self, s: usize, i: usize) -> u32 {
        self.seats
            .get(s)
            .map_or(0, |seat| mana::cell(&seat.mana_pool, i))
    }

    #[inline]
    fn set_pool_cell(&mut self, s: usize, i: usize, v: u32, ev: u16) -> Result<(), EmitError> {
        self.save_seat(s, seat_at::MANA_POOL + 4 * i, 4, ev)?;
        if let Some(b) = self
            .seats
            .get_mut(s)
            .and_then(|seat| seat.mana_pool.get_mut(4 * i..4 * i + 4))
        {
            b.copy_from_slice(&v.to_le_bytes());
        }
        Ok(())
    }

    #[inline]
    fn touched_seat(s: usize) -> (ObjRef, Touched) {
        (
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        )
    }

    /// `AddMana` (CR 106.4): `n` units of the word's key join the pool, in
    /// the cell of that key or the first empty cell. Mana of no type adds
    /// nothing (106.5). A 13th distinct unit is a capacity stall (05).
    #[inline]
    pub(super) fn fold_add_mana(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let s = self.seat(ev, K::AddMana)?;
        let key = mana::key_of(ev.c());
        let n = (ev.c() >> 16) & 0xff;
        if mana::ty(key) == mana::NO_TYPE || n == 0 {
            return Ok(Self::touched_seat(s));
        }
        if mana::ty(key) as usize >= mana::TYPES {
            return Err(EmitError::BadOperand(K::AddMana));
        }
        let at = (0..mana::CELLS)
            .find(|&i| {
                let c = self.pool_cell(s, i);
                mana::count(c) != 0 && mana::key_of(c) == key
            })
            .or_else(|| (0..mana::CELLS).find(|&i| mana::count(self.pool_cell(s, i)) == 0))
            .ok_or(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: 1,
                free: 0,
            }))?;
        let have = u32::from(mana::count(self.pool_cell(s, at)));
        if have + n > u32::from(u16::MAX) {
            return Err(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: have + n,
                free: u32::from(u16::MAX),
            }));
        }
        self.set_pool_cell(s, at, u32::from(key) | (have + n) << 16, ev.batch)?;
        Ok(Self::touched_seat(s))
    }

    /// `SpendMana` (CR 601.2h): `n` units of exactly the word's key leave
    /// the pool. Fewer in the pool is a bad operand: the payer checks first.
    #[inline]
    pub(super) fn fold_spend_mana(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::SpendMana;
        let s = self.seat(ev, k)?;
        let key = mana::key_of(ev.c());
        let n = (ev.c() >> 16) & 0xff;
        let at = (0..mana::CELLS)
            .find(|&i| {
                let c = self.pool_cell(s, i);
                mana::count(c) != 0 && mana::key_of(c) == key
            })
            .ok_or(EmitError::BadOperand(k))?;
        let have = u32::from(mana::count(self.pool_cell(s, at)));
        if n == 0 || n > have {
            return Err(EmitError::BadOperand(k));
        }
        let left = have - n;
        let v = if left == 0 {
            0
        } else {
            u32::from(key) | left << 16
        };
        self.set_pool_cell(s, at, v, ev.batch)?;
        Ok(Self::touched_seat(s))
    }

    /// `CastCommitted` (CR 601.2i, 602.2b): the caster's spells-cast tally
    /// rises by one for a spell (`a` with no stack source); an ability adds
    /// nothing here (its activation count is `Tally`'s).
    pub(super) fn fold_cast_committed(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let (s, spell) = self
            .slots
            .get(si)
            .map(|sl| (sl.controller() as usize, sl.stack_source == 0))
            .ok_or(EmitError::BadOperand(K::CastCommitted))?;
        if s >= self.history.len() {
            return Err(EmitError::BadOperand(K::CastCommitted));
        }
        if !spell {
            return Ok(Self::touched_seat(s));
        }
        self.save_tally(s, tally::CASTS, ev.batch)?;
        // CR 903.8: a commander cast from the command zone counts toward
        // its owner's tax. It saves then writes its own byte, after the
        // tally's save and before the tally's write, so a stall on either
        // save leaves the store as it was.
        let owner = self.commander_cast(si, ev)?;
        if let Some(t) = self
            .history
            .get_mut(s)
            .and_then(|h| h.get_mut(tally::CASTS))
        {
            *t = t.saturating_add(1);
        }
        let (r, mut t) = Self::touched_seat(s);
        t.seats |= owner;
        Ok((r, t))
    }

    /// `StackWord` (05 "Divide at cast"; CR 601.2c, 115.7): writes entry
    /// `index` of stack object `a`'s run of `count` targets to `b`. The
    /// slot's `targets_at` names the run ([`stack_word::at`]: first entry
    /// and count, 0 for none); the first write allocates the run
    /// (contiguous, set = free), and a later write must give the same
    /// count, but the write of the entry just past the run's last may give a
    /// larger one: the run grows to it ([`Self::grow_run`]). The allocation
    /// writes every other entry of the run
    /// [`stack_word::UNCHOSEN`], so an entry never written is told apart from
    /// seat 0. With `RELEASE` the run is freed and `targets_at` cleared. A
    /// full pool, or a run over [`stack_word::MAX_TARGETS`] (a choice run:
    /// [`stack_word::MAX_RUN`]), is a capacity stall.
    ///
    /// Every check and every save comes before the first write, so a stall
    /// on the undo mark leaves the store as it was (all or
    /// nothing).
    pub(super) fn fold_stack_word(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::StackWord;
        let si = self.live(ev.a)?;
        let (index, count) = ((ev.c() & 0xff) as usize, ((ev.c() >> 8) & 0xff) as usize);
        let pool = ev.c() >> 20;
        let stack = zone::stack(self.n);
        let at = match self.slots.get(si) {
            Some(sl) if sl.zone == stack => stack_word::run(sl.targets_at),
            _ => return Err(EmitError::BadOperand(k)),
        };
        let touched = Touched {
            slot: Some(si as u16),
            ..Touched::default()
        };
        if count == 0 || index >= count {
            return Err(EmitError::BadOperand(k));
        }
        // The 8 bits of count hold no targets run over its limit.
        if count > stack_word::MAX_RUN && pool != stack_word::TARGETS {
            return Err(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: count as u32,
                free: stack_word::MAX_RUN as u32,
            }));
        }
        if pool != stack_word::TARGETS {
            self.fold_choice_word(ev, si, index, count)?;
            return Ok((ObjRef::NONE, touched));
        }
        if ev.c() & stack_word::RELEASE != 0 {
            if at.is_none() {
                return Err(EmitError::BadOperand(k));
            }
            let plan = self.release_save(si, ev.batch)?;
            self.release_put(si, plan);
        } else {
            let (first, fresh) = match at {
                None => (self.find_run(count)?, true),
                // A run is written with the count it was allocated with, or grows.
                Some((f, n)) if n == count => (f, false),
                Some((f, n)) if index == n && count > n => {
                    self.grow_run(si, (f, n), count, ev)?;
                    return Ok((ObjRef::NONE, touched));
                }
                Some(_) => return Err(EmitError::BadOperand(k)),
            };
            let e = first + index;
            if e >= self.targets.len() {
                return Err(EmitError::BadOperand(k));
            }
            let words = if fresh {
                first..first + count
            } else {
                e..e + 1
            };
            if fresh {
                self.save_free_words(first, first + count, ev.batch)?;
                self.save_slot(si, slot_at::TARGETS_AT, 2, ev.batch)?;
            }
            for i in words.clone() {
                self.save_word(pool::TARGETS, i, ev.batch)?;
            }
            if fresh {
                for i in words {
                    self.put_free(i, false);
                    if let Some(t) = self.targets.get_mut(i) {
                        *t = ObjRef::from_u32(stack_word::UNCHOSEN);
                    }
                }
                self.put_targets_at(si, stack_word::at(first, count));
            }
            if let Some(t) = self.targets.get_mut(e) {
                *t = ObjRef::from_u32(ev.b);
            }
        }
        Ok((ObjRef::NONE, touched))
    }

    /// Grows the targets run `(first, n)` of the stack object in slot `si` to
    /// `count` entries (CR 601.2c: a word with no bound that found more to
    /// choose): it moves to a free piece of the pool, which may take in its old
    /// entries, keeps each entry at its place, puts `ev`'s after them and gives
    /// the rest [`stack_word::UNCHOSEN`]. Every save comes before the first write.
    #[cold]
    #[inline(never)]
    fn grow_run(
        &mut self,
        si: usize,
        (first, n): (usize, usize),
        count: usize,
        ev: &Event,
    ) -> Result<(), EmitError> {
        let old = first..first + n;
        let step = if count > stack_word::MAX_RUN {
            stack_word::LONG_STEP
        } else {
            1
        };
        let to = (0..self.targets.len().saturating_sub(count - 1))
            .step_by(step)
            .find(|&f| (f..f + count).all(|i| self.free_bit(i) || old.contains(&i)))
            .ok_or(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: count as u32,
                free: 0,
            }))?;
        self.save_free_words(first, first + n, ev.batch)?;
        self.save_free_words(to, to + count, ev.batch)?;
        self.save_slot(si, slot_at::TARGETS_AT, 2, ev.batch)?;
        for i in old
            .clone()
            .chain((to..to + count).filter(|i| !old.contains(i)))
        {
            self.save_word(pool::TARGETS, i, ev.batch)?;
        }
        let mut kept = [ObjRef::from_u32(stack_word::UNCHOSEN); stack_word::MAX_TARGETS];
        // Engine point (CR 601.2c; wrong): the targets chosen before are lost.
        if !crate::mutant::on("grown-run-forgets-its-targets") {
            for (k, t) in kept.iter_mut().zip(self.targets.iter().skip(first).take(n)) {
                *k = *t;
            }
        }
        if let Some(k) = kept.get_mut(n) {
            *k = ObjRef::from_u32(ev.b);
        }
        for i in old {
            if let Some(t) = self.targets.get_mut(i) {
                *t = ObjRef::NONE;
            }
            self.put_free(i, true);
        }
        for (i, k) in (to..to + count).zip(kept) {
            if let Some(t) = self.targets.get_mut(i) {
                *t = k;
            }
            self.put_free(i, false);
        }
        self.put_targets_at(si, stack_word::at(to, count));
        Ok(())
    }

    /// Frees slot `si`'s targets run, if it has one, and clears its
    /// `targets_at`: every way a stack object leaves the stack (resolved,
    /// countered, moved; `ZoneMove` and `PopStack` call it) frees its run,
    /// so none leaks into a capacity stall (05, CR 608.2n, 701.6a).
    ///
    /// The save half: journals the run's entries, their free words and
    /// `targets_at`, and writes nothing. It returns the plan (the run's
    /// entries, none for no run) that [`Self::release_put`] writes.
    pub(super) fn release_save(
        &mut self,
        si: usize,
        ev: u16,
    ) -> Result<Option<Release>, EmitError> {
        let targets = self.targets_release_save(si, ev)?;
        let choices = self.choice_release_save(si, ev)?;
        Ok((targets.is_some() || choices.is_some()).then_some(Release { targets, choices }))
    }

    /// The write half of [`Self::release_save`]: frees both runs. It cannot
    /// fail.
    pub(super) fn release_put(&mut self, si: usize, plan: Option<Release>) {
        let Some(p) = plan else {
            return;
        };
        self.targets_release_put(si, p.targets);
        self.choice_release_put(si, p.choices);
    }

    fn targets_release_save(
        &mut self,
        si: usize,
        ev: u16,
    ) -> Result<Option<(usize, usize)>, EmitError> {
        let at = self.slots.get(si).map_or(0, |sl| sl.targets_at);
        let Some((first, count)) = stack_word::run(at) else {
            return Ok(None);
        };
        let end = (first + count).min(self.targets.len());
        for i in first..end {
            self.save_word(pool::TARGETS, i, ev)?;
        }
        self.save_free_words(first, end, ev)?;
        self.save_slot(si, slot_at::TARGETS_AT, 2, ev)?;
        Ok(Some((first, end)))
    }

    /// The write half of a targets release: frees the planned entries and
    /// clears `targets_at`. It cannot fail.
    fn targets_release_put(&mut self, si: usize, plan: Option<(usize, usize)>) {
        let Some((first, end)) = plan else {
            return;
        };
        for i in first..end {
            if let Some(t) = self.targets.get_mut(i) {
                *t = ObjRef::NONE;
            }
            self.put_free(i, true);
        }
        self.put_targets_at(si, 0);
    }

    pub(super) fn put_targets_at(&mut self, si: usize, v: u16) {
        if let Some(sl) = self.slots.get_mut(si) {
            sl.targets_at = v;
        }
    }

    fn free_bit(&self, i: usize) -> bool {
        self.targets_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) != 0)
    }

    /// Journals each free word that entries `first..end` touch, once.
    pub(super) fn save_free_words(
        &mut self,
        first: usize,
        end: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if first >= end {
            return Ok(());
        }
        for w in first / 32..=(end - 1) / 32 {
            if w < self.targets_free.len() {
                self.save_word(pool::TARGETS_FREE, w, ev)?;
            }
        }
        Ok(())
    }

    pub(super) fn put_free(&mut self, i: usize, free: bool) {
        if let Some(w) = self.targets_free.get_mut(i / 32) {
            if free {
                *w |= 1 << (i % 32);
            } else {
                *w &= !(1 << (i % 32));
            }
        }
    }

    /// The first entry of the lowest free run of `count` entries; writes nothing.
    pub(super) fn find_run(&self, count: usize) -> Result<usize, EmitError> {
        self.find_run_skip(count, None)
    }

    /// Like [`Self::find_run`], skipping entries inside `skip` (`start..end`).
    pub(super) fn find_run_skip(
        &self,
        count: usize,
        skip: Option<(usize, usize)>,
    ) -> Result<usize, EmitError> {
        let mut starts = 0..self.targets.len().saturating_sub(count - 1);
        let fits = |f: &usize| {
            (*f..*f + count)
                .all(|i| self.free_bit(i) && !skip.is_some_and(|(s, e)| i >= s && i < e))
        };
        // Engine point (CR 603.2c; wrong): a long run starts at the first free entry,
        // which its word cannot say.
        let found = if count > stack_word::MAX_RUN && !crate::mutant::on("long-run-starts-anywhere")
        {
            starts.step_by(stack_word::LONG_STEP).find(fits)
        } else {
            starts.find(fits)
        };
        found.ok_or(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Pool,
            need: count as u32,
            free: 0,
        }))
    }
}
