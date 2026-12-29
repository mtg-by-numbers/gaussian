//! The store's LKI spill pool (D17, D-ARCH1): the facts word of an object
//! that left with one, and the pool's free list.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("LKI spill
//! pool") and [lki.toml](../../../../../docs/hld/layouts/lki.toml). A fresh
//! LKI row whose object had a nonzero facts word takes one entry
//! (`layouts/06-lki-spill.toml`), kind [`lki_spill_kind::FACTS`], and the
//! copied `chars` entry's `spill` field names it as `id + 1` (0 none, as a
//! derived spill chain uses `END` for the end). The row is shared by every
//! holder of one departed object, so the word is stored once; the fold that
//! frees the row (its reference count reaches zero) returns its chain to the
//! header's free list. A spell that left the stack under an ability that
//! copies it also keeps its image (CR 608.2h, 707.10), in at most eight
//! [`lki_spill_kind::SPELL`] entries chained after the others: X, cast flags,
//! routine, cast-as mode, choices and targets as it last held them, written by
//! the `GroupLki` fold ([`lki_row_spell`] reads them back). More than
//! [`MAX_SPELL_WORDS`] words is a capacity stall. The counters it had take as
//! many [`lki_spill_kind::COUNTERS`] entries as they need (CR 122.2 knows no
//! most number of kinds); only a full pool stops them.
//!
//! Journal (all or nothing, as every fold here): the pool header's 8 bytes at
//! offset 0 and each entry's 16 bytes at `16 x id`, under
//! [`region::LKI`](crate::journal::region::LKI) with target
//! [`target::LKI_SPILL`].

use super::*;
use crate::facts::{self as reg, WORDS, lki_spill_kind};
use crate::store::d01_store_identity_zones::{CounterCell, Slot};
use crate::store::d06_layers::{ChEntry, LkiSpill, LkiSpillPool};
use crate::zone::END;

mod ability;
mod attached;
mod attacking;
mod kept;
pub use ability::{AbilityImage, lki_awaits, lki_row_ability};
pub use attached::{
    FIGHTS, MAX_ATTACHED, MAX_BLOCKING, combat_blocked_by, lki_row_attached, lki_row_blocked_by,
    lki_row_blocking, lki_row_objects_retarget, lki_row_stickers,
};
pub use attacking::{
    attacked_kept_unread, combat_attacked, lki_row_attacked, lki_row_attacked_retarget,
};
pub use kept::{KeptCells, lki_row_cells};
pub(in crate::event::emit) use kept::{kept_row, kept_tail};

/// Byte offset of the copied `chars` entry's `spill` field, which names the
/// row's chain in the store's pool (never a derived id).
const SPILL: usize = core::mem::offset_of!(ChEntry, spill);

/// Cells one `COUNTERS` entry holds, in the slot's own `kind 8 | n 24` form.
const CELLS_PER_ENTRY: usize = 3;

/// The spill entries one fold takes, the first of the pool's free list
/// as the fold found it, in its order: planned and journalled by [`Regions::spill_reserve`],
/// then written by [`Regions::lki_spill_take`].
pub(in crate::event::emit) struct Spills {
    /// Entries planned so far.
    n: usize,
    /// Entries taken so far.
    at: usize,
    /// The free-list head after the planned entries.
    tail: u16,
    /// Whether the free list's head has been read.
    started: bool,
    /// Whether the header's prior bytes are journalled.
    header: bool,
    /// Counter cells (`kind 8 | n 24`) a fresh row keeps (`spills_counters`) and count.
    obj: u32,
    pub(super) ncells: u8,
    /// Departing spell image (`spills_spell`) and `SPELL` entry count.
    spell: u32,
    pub(super) nspell: u8,
    /// Departing host's attached objects (`spills_attached`) and count.
    host: u32,
    pub(super) natt: u8,
    /// A creature that departs from a combat (`spills_blocking`), and how many it fought are kept.
    fighter: u32,
    pub(super) nblk: u16,
    /// The departing object whose stickers are kept (`spills_stickers`), and how many it has.
    worn: u32,
    pub(super) nstickers: u8,
}

impl Spills {
    pub(in crate::event::emit) const EMPTY: Self = Self {
        n: 0,
        at: 0,
        tail: END,
        started: false,
        header: false,
        obj: 0,
        ncells: 0,
        spell: 0,
        nspell: 0,
        host: 0,
        natt: 0,
        fighter: 0,
        nblk: 0,
        worn: 0,
        nstickers: 0,
    };
}

fn pool_full() -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Pool,
        need: 1,
        free: 0,
    })
}

/// An entry as its 16 spec bytes.
fn entry_to_bytes(e: &LkiSpill) -> [u8; LkiSpill::SIZE] {
    let mut b = [0u8; LkiSpill::SIZE];
    b[0..2].copy_from_slice(&e.next.to_le_bytes());
    b[2] = e.kind;
    b[3] = e.count;
    for (pair, x) in b[4..].as_chunks_mut::<2>().0.iter_mut().zip(e.items) {
        *pair = x.to_le_bytes();
    }
    b
}

/// An entry from its 16 spec bytes.
fn entry_from_bytes(b: &[u8]) -> Option<LkiSpill> {
    let p = b.get(..LkiSpill::SIZE)?;
    let mut items = [0u16; 6];
    let rest = p.get(4..)?;
    for (x, pair) in items.iter_mut().zip(rest.as_chunks::<2>().0) {
        *x = u16::from_le_bytes(*pair);
    }
    let at = |i: usize| p.get(i).copied().unwrap_or(0);
    Some(LkiSpill {
        next: u16::from_le_bytes([at(0), at(1)]),
        kind: at(2),
        count: at(3),
        items,
    })
}

/// The pool header as its 8 spec bytes.
fn pool_to_bytes(h: &LkiSpillPool) -> [u8; LkiSpillPool::SIZE] {
    let mut b = [0u8; LkiSpillPool::SIZE];
    b[0..2].copy_from_slice(&h.free.to_le_bytes());
    b[2..4].copy_from_slice(&h.used.to_le_bytes());
    b[4..6].copy_from_slice(&h.high.to_le_bytes());
    b[6..8].copy_from_slice(&h.reserve.to_le_bytes());
    b
}

/// The rollback side of [`pool_to_bytes`].
fn pool_from_bytes(b: &[u8]) -> Option<LkiSpillPool> {
    let p = b.get(..LkiSpillPool::SIZE)?;
    let at = |i: usize| p.get(i).copied().unwrap_or(0);
    Some(LkiSpillPool {
        free: u16::from_le_bytes([at(0), at(1)]),
        used: u16::from_le_bytes([at(2), at(3)]),
        high: u16::from_le_bytes([at(4), at(5)]),
        reserve: u16::from_le_bytes([at(6), at(7)]),
    })
}

/// The first entry of `l`'s spill chain in the store's pool (its `spill`
/// field, `id + 1`, 0 for none), or `END`.
pub fn chain_head(l: &Lki) -> u16 {
    u16::from_le_bytes([l.chars_copy[SPILL], l.chars_copy[SPILL + 1]])
        .checked_sub(1)
        .unwrap_or(END)
}

/// The facts word LKI row `l` holds in the store's `spill` pool, or none: the
/// entry of kind [`lki_spill_kind::FACTS`] at the head of its chain.
pub fn lki_row_facts(l: &Lki, spill: &[LkiSpill]) -> Option<u64> {
    let e = spill.get(usize::from(chain_head(l)))?;
    if e.kind != lki_spill_kind::FACTS || !(WORDS..=WORDS + 1).contains(&usize::from(e.count)) {
        return None;
    }
    reg::from_words(&e.items)
}

/// Counters of kind `id` that LKI row `l` holds in the store's `spill` pool
/// ([`lki_row_cells`]; CR 608.2h), 0 when it holds none. Kind 0 is the operand "of
/// every kind" (CR 122.1): the cells' total.
pub fn lki_row_counter(l: &Lki, spill: &[LkiSpill], id: u8) -> u32 {
    lki_row_cells(l, spill)
        .filter(|c| id == 0 || c & 0xff == u32::from(id))
        .fold(0, |sum, c| sum.saturating_add(c >> 8))
}

/// Spill entries a fresh row needs for `facts` and the planned `Spills` counts.
#[inline(always)]
pub(super) fn entries_for(facts: Option<u64>, s: &Spills) -> usize {
    usize::from(facts.is_some_and(|w| w != 0))
        + usize::from(s.ncells).div_ceil(CELLS_PER_ENTRY)
        + usize::from(s.nspell)
        + attached::entries(s.natt)
        + usize::from(s.nblk).div_ceil(CELLS_PER_ENTRY)
        + usize::from(s.nstickers).div_ceil(CELLS_PER_ENTRY)
}

/// Most words a spell's image takes: 8 entries of three, X and the flags, the
/// counts, then 22 words of choices and targets. More is a capacity stall.
pub const MAX_SPELL_WORDS: usize = 24;

/// The bits of a spell image's `cast_as` mode in the packed counts word.
const CAST_AS_BITS: u32 = 6;
const CAST_AS_MASK: u8 = (1 << CAST_AS_BITS) - 1;
// The highest cast-as mode must fit the field, or a spell image drops it.
const _: () = assert!((super::super::cast_as::MAX as u32) < 1 << CAST_AS_BITS);
// Word 1 counts the choices and the targets in five bits each.
const _: () = assert!(MAX_SPELL_WORDS - 2 <= 0x1f);

/// Words one `SPELL` entry holds.
const WORDS_PER_ENTRY: usize = 3;

/// A spell as it last was on the stack, read from an LKI row's `SPELL`
/// entries (CR 608.2h, 707.10).
#[derive(Clone, Copy, Debug)]
pub struct SpellImage {
    /// X (CR 107.3).
    pub cast_x: u16,
    /// The slot's cast flags: the kick bits and the way it was cast.
    pub cast_flags: u16,
    /// The slot's cast-as mode.
    pub cast_as: u8,
    /// The slot's routine id: the spell's routine, as `PushSpell` named it.
    pub routine: u16,
    nt: u8,
    nc: u8,
    words: [u32; MAX_SPELL_WORDS],
}

impl SpellImage {
    /// The choice words it held.
    pub fn choices(&self) -> &[u32] {
        let at = 2;
        self.words.get(at..at + usize::from(self.nc)).unwrap_or(&[])
    }

    /// The targets it held last, as `ObjRef` words (a player is a small
    /// number).
    pub fn targets(&self) -> &[u32] {
        let at = 2 + usize::from(self.nc);
        self.words.get(at..at + usize::from(self.nt)).unwrap_or(&[])
    }
}

/// The `SPELL` entry ids of row `l`'s chain, in order, and how many.
fn spell_chain(l: &Lki, spill: &[LkiSpill]) -> ([u16; 8], usize) {
    let mut ids = [END; 8];
    let (mut at, mut n, mut steps) = (chain_head(l), 0usize, 0usize);
    while let Some(e) = spill.get(usize::from(at)).filter(|_| steps <= spill.len()) {
        if e.kind == lki_spill_kind::SPELL {
            let Some(dst) = ids.get_mut(n) else {
                return (ids, 0);
            };
            *dst = at;
            n += 1;
        }
        at = e.next;
        steps += 1;
    }
    (ids, n)
}

/// The image of the spell LKI row `l` holds in the store's `spill` pool, or
/// none when it holds no `SPELL` entry.
pub fn lki_row_spell(l: &Lki, spill: &[LkiSpill]) -> Option<SpellImage> {
    let (ids, n) = spell_chain(l, spill);
    let mut words = [0u32; MAX_SPELL_WORDS];
    let mut w = 0usize;
    for &id in ids.iter().take(n) {
        let e = spill.get(usize::from(id))?;
        for pair in e.items.as_chunks::<2>().0.iter().take(usize::from(e.count)) {
            *words.get_mut(w)? = u32::from(pair[0]) | u32::from(pair[1]) << 16;
            w += 1;
        }
    }
    let head = *words.first()?;
    let counts = *words.get(1)?;
    let (nt, nc) = (((counts >> 22) & 0x1f) as u8, ((counts >> 27) & 0x1f) as u8);
    (n != 0 && w == 2 + usize::from(nt) + usize::from(nc)).then_some(SpellImage {
        cast_x: head as u16,
        cast_flags: (head >> 16) as u16,
        cast_as: ((counts >> 16) & u32::from(CAST_AS_MASK)) as u8,
        routine: counts as u16,
        nt,
        nc,
        words,
    })
}

/// Rewrites each target word of the spell image row `l` holds with `f`, in
/// place: the canonical form renumbers object references (`gx-blob`). A
/// player is a small number and `f` leaves it.
///
/// An ability's source is one too, and so are its choices (CR 702.49c: a returned attacker's defender).
pub fn lki_row_spell_retarget(l: &Lki, spill: &mut [LkiSpill], f: impl Fn(u32) -> u32) {
    let ability = ability::retarget(l, spill, &f);
    let (ids, n) = spell_chain(l, spill);
    let Some(counts) = ids
        .first()
        .and_then(|&id| spill.get(usize::from(id)))
        .and_then(|e| e.items.get(2..4))
        .and_then(|p| match p {
            [lo, hi] => Some(u32::from(*lo) | u32::from(*hi) << 16),
            _ => None,
        })
    else {
        return;
    };
    let (nt, nc) = (
        ((counts >> 22) & 0x1f) as usize,
        ((counts >> 27) & 0x1f) as usize,
    );
    let from = if ability { 2 } else { 2 + nc };
    for w in from..2 + nc + nt {
        let Some(e) = ids
            .get(w / WORDS_PER_ENTRY)
            .filter(|_| w / WORDS_PER_ENTRY < n)
            .and_then(|&id| spill.get_mut(usize::from(id)))
        else {
            return;
        };
        let at = 2 * (w % WORDS_PER_ENTRY);
        if let Some([lo, hi]) = e.items.get_mut(at..at + 2) {
            let v = f(u32::from(*lo) | u32::from(*hi) << 16);
            (*lo, *hi) = (v as u16, (v >> 16) as u16);
        }
    }
}

/// The nonzero counter cells of a slot, one for each kind: its inline cells, then its chain in
/// the counter spill pool, which each [`SlotCells::next`] is handed.
struct SlotCells {
    inline: [u32; 3],
    i: usize,
    at: u16,
    steps: usize,
}

impl SlotCells {
    fn of(s: &Slot) -> Self {
        Self {
            inline: [s.counters_0, s.counters_1, s.counters_2],
            i: 0,
            at: s.spill,
            steps: 0,
        }
    }

    fn next(&mut self, pool: &[CounterCell]) -> Option<u32> {
        loop {
            let c = if let Some(&c) = self.inline.get(self.i) {
                self.i += 1;
                c
            } else {
                let c = pool
                    .get(usize::from(self.at))
                    .filter(|_| self.steps < pool.len())?;
                self.at = c.next;
                self.steps += 1;
                c.cell
            };
            if c != 0 {
                return Some(c);
            }
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// Records the counter cells object `obj` has now, for the fresh row the
    /// fold is about to hold (CR 608.2h, 122.2): the fold runs before the
    /// departing batch's `ZoneMove`, so the slot still has them. An ability
    /// or an object that is gone has none.
    #[inline]
    pub(in crate::event::emit) fn spills_counters(
        &mut self,
        s: &mut Spills,
        obj: u32,
    ) -> Result<(), EmitError> {
        // Mutant: the departing source's counters are not kept.
        if crate::mutant::on("lki-counters-dropped") {
            return Ok(());
        }
        let Some(slot) = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|si| self.slots.get(usize::from(si)))
            .filter(|x| x.stack_source == 0)
        else {
            return Ok(());
        };
        // The common departure has no counter: one test, no walk.
        if slot.counters_0 | slot.counters_1 | slot.counters_2 == 0 && slot.spill == END {
            return Ok(());
        }
        self.spills_counters_some(s, obj, SlotCells::of(slot));
        Ok(())
    }

    /// Whether LKI row `row` keeps for `obj` the counters it has now, and `facts`. An object that phased out
    /// before may have changed in no more than those since then (CR 608.2h, 702.26d).
    #[cold]
    pub(super) fn keeps_as_it_is(&self, row: usize, obj: u32, facts: Option<u64>) -> bool {
        let Some(l) = self.lki_used(row) else {
            return false;
        };
        let mut now = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|si| self.slots.get(usize::from(si)))
            .filter(|x| x.stack_source == 0)
            .map(SlotCells::of);
        let now = core::iter::from_fn(|| now.as_mut()?.next(self.counter_spill));
        lki_row_facts(l, self.lki_spill) == facts.filter(|&w| w != 0)
            && lki_row_cells(l, self.lki_spill).eq(now)
    }

    /// [`Self::spills_counters`] for an object that has the counters `cells`.
    #[cold]
    #[inline(never)]
    fn spills_counters_some(&self, s: &mut Spills, obj: u32, mut cells: SlotCells) {
        s.obj = obj;
        s.ncells = core::iter::from_fn(|| cells.next(self.counter_spill)).count() as u8;
    }

    /// Records that departing spell `obj` keeps its image for the fresh row
    /// the fold is about to hold (CR 608.2h, 707.10): the fold runs before the
    /// batch's `ZoneMove`, so its X, flags, choices and targets are still
    /// there. Nothing but a spell on the stack has one; an image past
    /// [`MAX_SPELL_WORDS`] is a pool capacity stall, never a shortened list.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn spills_spell(
        &mut self,
        s: &mut Spills,
        obj: u32,
    ) -> Result<(), EmitError> {
        let Some(slot) = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|si| self.slots.get(usize::from(si)))
            .filter(|x| ability::has_image(x) && x.zone == zone::stack(self.n))
        else {
            return Ok(());
        };
        let nt = stack_word::run(slot.targets_at).map_or(0, |(_, n)| n);
        let nc = stack_word::run(slot.choice_at).map_or(0, |(_, n)| n);
        let words = 2 + nt + nc;
        if words > MAX_SPELL_WORDS || slot.cast_as > CAST_AS_MASK {
            return Err(pool_full());
        }
        s.spell = obj;
        s.nspell = words.div_ceil(WORDS_PER_ENTRY) as u8 + u8::from(slot.stack_source != 0);
        Ok(())
    }

    /// The words of spell `obj`'s image and how many.
    fn spell_words(&self, obj: u32) -> ([u32; MAX_SPELL_WORDS], usize) {
        let mut w = [0u32; MAX_SPELL_WORDS];
        let Some(slot) = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|si| self.slots.get(usize::from(si)))
        else {
            return (w, 0);
        };
        let (tf, nt) = stack_word::run(slot.targets_at).unwrap_or((0, 0));
        let (cf, nc) = stack_word::run(slot.choice_at).unwrap_or((0, 0));
        let n = 2 + nt + nc;
        if n > MAX_SPELL_WORDS {
            return (w, 0);
        }
        let mut put = |i: usize, v: u32| {
            if let Some(d) = w.get_mut(i) {
                *d = v;
            }
        };
        put(0, u32::from(slot.cast_x) | u32::from(slot.cast_flags) << 16);
        put(
            1,
            u32::from(slot.stack_ability)
                | u32::from(slot.cast_as & CAST_AS_MASK) << 16
                | (nt as u32) << 22
                | (nc as u32) << 27,
        );
        for i in 0..nc {
            put(2 + i, self.choices.get(cf + i).copied().unwrap_or(0));
        }
        for i in 0..nt {
            put(
                2 + nc + i,
                self.targets.get(tf + i).map_or(0, |t| t.to_u32()),
            );
        }
        (w, n)
    }

    /// Takes the fold's spell image into `SPELL` entries chained after `head`
    /// (the entry the row has so far, or `END`); returns the chain's head.
    /// They were planned beside the others.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_spell(
        &mut self,
        s: &mut Spills,
        head: u16,
    ) -> u16 {
        let (words, total) = self.spell_words(s.spell);
        s.nspell = 0;
        let ability = crate::store::resolve(self.slots, ObjRef::from_u32(s.spell))
            .and_then(|si| self.slots.get(usize::from(si)).copied())
            .filter(|x| x.stack_source != 0);
        let head = ability.map_or(head, |x| self.chain_ability(s, head, &x));
        let (mut first, mut prev) = (head, self.spill_last(head));
        for chunk in words.get(..total).unwrap_or(&[]).chunks(WORDS_PER_ENTRY) {
            let id = self.spill_pop(s);
            let mut items = [0u16; 6];
            for (pair, w) in items.as_chunks_mut::<2>().0.iter_mut().zip(chunk) {
                *pair = [*w as u16, (*w >> 16) as u16];
            }
            if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
                *e = LkiSpill {
                    next: END,
                    kind: lki_spill_kind::SPELL,
                    count: chunk.len() as u8,
                    items,
                };
            }
            if prev == END {
                first = id;
            } else if let Some(e) = self.lki_spill.get_mut(usize::from(prev)) {
                e.next = id;
            }
            prev = id;
        }
        first
    }

    /// Plans `need more spill entries for the fold's [`Spills`], journaling
    /// the pool header once and each planned entry.
    pub(in crate::event::emit) fn spill_reserve(
        &mut self,
        s: &mut Spills,
        need: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if need == 0 {
            return Ok(());
        }
        let first = if s.started {
            s.tail
        } else {
            self.lki_spill_pool.free
        };
        let mut at = first;
        let mut n = 0usize;
        while n < need {
            let Some(e) = self.lki_spill.get(usize::from(at)) else {
                return Err(pool_full());
            };
            at = e.next;
            n += 1;
            if n < need && at == END {
                return Err(pool_full());
            }
        }
        if self.mb.is_open() {
            if !s.header {
                let h = pool_to_bytes(self.lki_spill_pool);
                self.save::<{ region::LKI }>(target::LKI_SPILL, 0, &h, ev)?;
            }
            let mut id = first;
            for _ in 0..need {
                let e = self.lki_spill.get(usize::from(id)).ok_or_else(pool_full)?;
                let (b, next) = (entry_to_bytes(e), e.next);
                self.save::<{ region::LKI }>(
                    target::LKI_SPILL,
                    LkiSpill::SIZE * usize::from(id),
                    &b,
                    ev,
                )?;
                id = next;
            }
        }
        s.header = true;
        s.started = true;
        s.tail = at;
        s.n += need;
        Ok(())
    }

    /// Takes the next planned spill entry for facts word `w`: writes the
    /// entry, advances the free list and raises `used` and `high`. Returns
    /// the entry's id, or `END` when the plan is used up.
    pub(in crate::event::emit) fn lki_spill_take(&mut self, s: &mut Spills, w: u64) -> u16 {
        let id = self.spill_pop(s);
        let w = reg::to_words(w);
        if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
            *e = LkiSpill {
                next: END,
                kind: lki_spill_kind::FACTS,
                count: WORDS as u8,
                items: [w[0], w[1], w[2], w[3], 0, 0],
            };
        }
        id
    }

    /// Takes the fold's counter cells into `COUNTERS` entries chained after
    /// `head` (the facts entry, or `END`); returns the chain's head. They
    /// were planned beside the facts entry.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_cells(
        &mut self,
        s: &mut Spills,
        head: u16,
    ) -> u16 {
        s.ncells = 0;
        let Some(mut cells) = crate::store::resolve(self.slots, ObjRef::from_u32(s.obj))
            .and_then(|si| self.slots.get(usize::from(si)))
            .map(SlotCells::of)
        else {
            return head;
        };
        self.chain_words(s, head, lki_spill_kind::COUNTERS, |r| {
            cells.next(r.counter_spill)
        })
    }

    /// Writes the cells `next` gives into planned `COUNTERS` entries at the end of the chain that
    /// starts at `head` (`END` for none); returns the chain's head.
    fn chain_words(
        &mut self,
        s: &mut Spills,
        head: u16,
        kind: u8,
        mut next: impl FnMut(&Self) -> Option<u32>,
    ) -> u16 {
        let (mut first, mut prev) = (head, self.spill_last(head));
        loop {
            let (mut items, mut count) = ([0u16; 2 * CELLS_PER_ENTRY], 0u8);
            for pair in items.as_chunks_mut::<2>().0 {
                let Some(c) = next(self) else { break };
                *pair = [c as u16, (c >> 16) as u16];
                count += 1;
            }
            if count == 0 {
                return first;
            }
            let id = self.spill_pop(s);
            if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
                *e = LkiSpill {
                    next: END,
                    kind,
                    count,
                    items,
                };
            }
            if prev == END {
                first = id;
            } else if let Some(e) = self.lki_spill.get_mut(usize::from(prev)) {
                e.next = id;
            }
            prev = id;
        }
    }

    /// Pops the next planned entry off the free list (raising `used` and
    /// `high`), or `END` when the plan is used up.
    fn spill_pop(&mut self, s: &mut Spills) -> u16 {
        if s.at >= s.n {
            return END;
        }
        let h = &mut *self.lki_spill_pool;
        let id = h.free;
        // A planned entry is written only after it is taken, so it still names the next.
        let Some(next) = self.lki_spill.get(usize::from(id)).map(|e| e.next) else {
            return END;
        };
        s.at += 1;
        h.free = next;
        h.used = h.used.saturating_add(1);
        if h.high < h.used {
            h.high = h.used;
        }
        id
    }

    /// Journals the entries [`Self::lki_spill_free_put`] frees for row `row`
    /// and the pool header, before [`Self::lki_release_put`] zeroes the row.
    pub(super) fn lki_spill_free_save(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        let mut id = self.lki.get(row).map_or(END, chain_head);
        if id == END || !self.mb.is_open() {
            return Ok(());
        }
        let h = pool_to_bytes(self.lki_spill_pool);
        self.save::<{ region::LKI }>(target::LKI_SPILL, 0, &h, ev)?;
        let mut steps = 0usize;
        while let Some(&e) = self
            .lki_spill
            .get(usize::from(id))
            .filter(|_| steps < self.lki_spill.len())
        {
            let off = LkiSpill::SIZE * usize::from(id);
            self.save::<{ region::LKI }>(target::LKI_SPILL, off, &entry_to_bytes(&e), ev)?;
            id = e.next;
            steps += 1;
        }
        Ok(())
    }

    /// Returns row `row`'s spill chain to the free list, lowering `used`.
    pub(super) fn lki_spill_free_put(&mut self, row: usize) {
        let mut id = self.lki.get(row).map_or(END, chain_head);
        let mut steps = 0usize;
        while steps < self.lki_spill.len() {
            let Some(e) = self.lki_spill.get_mut(usize::from(id)) else {
                return;
            };
            let next = core::mem::replace(&mut e.next, self.lki_spill_pool.free);
            attacking::set_word(e, 0);
            self.lki_spill_pool.free = id;
            self.lki_spill_pool.used = self.lki_spill_pool.used.saturating_sub(1);
            id = next;
            steps += 1;
        }
    }
}

/// Rollback of one [`target::LKI_SPILL`] record: the header's 8 bytes at
/// offset 0, or an entry at `16 x id`.
pub(in crate::event::emit) fn restore<B>(r: &mut Regions<'_, B>, off: usize, p: &[u8]) -> bool {
    if p.len() == LkiSpillPool::SIZE {
        let (Some(h), 0) = (pool_from_bytes(p), off) else {
            return false;
        };
        *r.lki_spill_pool = h;
        return true;
    }
    if !off.is_multiple_of(LkiSpill::SIZE) {
        return false;
    }
    let Some(e) = entry_from_bytes(p) else {
        return false;
    };
    match r.lki_spill.get_mut(off / LkiSpill::SIZE) {
        Some(x) => {
            *x = e;
            true
        }
        None => false,
    }
}
