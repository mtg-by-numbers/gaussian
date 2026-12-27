//! The counters an object had as it left, kept for a trigger its own leaving made (CR 122.2,
//! 122.8, 603.10a, 608.2h).
//!
//! Such a trigger is written after the move, when the slot's cells are gone, so its
//! `TriggerPend` row carries them: `c` words behind everything else, one entry for each object,
//! `[object 2 | n 1 | n cells of 2 words]`, low word first, a cell in the slot's own
//! `kind 8 | n 24` form. `n` has [`KEPT_ATTACKS`] set for an object that was attacking. They are
//! there only when an ability that reads counters triggered (`gx-core::act::lki::left`).
//!
//! The fold writes them behind the last-known row of the object, which any holder of this
//! departure may have made, unless the row has its counters already. The first cell goes into the
//! two spare words of the row's `FACTS` entry, whose `count` is then [`WORDS`]` + 1`, where the
//! object was no attacker (those words are its attack target otherwise, `attacking`); the others
//! take `COUNTERS` entries of three. More kinds than [`MAX_CELLS`] and a full pool are the
//! capacity stall `Pool`, answered before the first write.

use super::*;

/// The words of an entry of the tail before its cells.
const KEPT_HEAD: usize = 3;
/// Most words of one object's entry.
pub const KEPT_WORDS: usize = KEPT_HEAD + 2 * MAX_CELLS;
/// Set in an entry's `n`: the object was attacking as it left.
const KEPT_ATTACKS: u16 = 0x100;

/// The counters one object had as it left.
#[derive(Clone, Copy, Debug)]
pub struct KeptCells {
    /// The object.
    pub obj: u32,
    /// Its cells, `n` of them.
    pub cells: [u32; MAX_CELLS],
    /// How many kinds: one more than [`MAX_CELLS`] for an object with more than that, which no
    /// row can keep.
    pub n: u8,
    /// Whether it was attacking.
    pub attacks: bool,
}

impl KeptCells {
    /// No object.
    pub const NONE: Self = Self {
        obj: 0,
        cells: [0; MAX_CELLS],
        n: 0,
        attacks: false,
    };

    /// Whether slot `s` holds a counter (CR 122.1: never an ability).
    #[inline(always)]
    pub fn any(s: &Slot) -> bool {
        s.stack_source == 0 && Self::bits(s) != 0
    }

    /// Nonzero when slot `s` holds a counter, or is an ability that has no counters.
    #[inline(always)]
    pub fn bits(s: &Slot) -> u32 {
        const { assert!(END == u16::MAX) };
        s.counters_0 | s.counters_1 | s.counters_2 | u32::from(!s.spill)
    }

    /// The counters on slot `s` of object `obj`, `None` when it has none.
    pub fn of(obj: u32, s: &Slot, pool: &[CounterCell]) -> Option<Self> {
        let (cells, n) = slot_cells(s, pool).unwrap_or(([0; MAX_CELLS], MAX_CELLS + 1));
        (n != 0).then_some(Self {
            obj,
            cells,
            n: n as u8,
            attacks: s.status & crate::zone::status::ATTACKING != 0,
        })
    }

    /// Writes this entry at the start of `w`; returns its words, `None` when it does not fit.
    pub fn put(&self, w: &mut [u16]) -> Option<usize> {
        let held = usize::from(self.n).min(MAX_CELLS);
        let end = KEPT_HEAD + 2 * held;
        let (head, cells) = w.get_mut(..end)?.split_at_mut_checked(KEPT_HEAD)?;
        let flag = if self.attacks { KEPT_ATTACKS } else { 0 };
        head.copy_from_slice(&[
            self.obj as u16,
            (self.obj >> 16) as u16,
            u16::from(self.n) | flag,
        ]);
        for (pair, c) in cells.as_chunks_mut::<2>().0.iter_mut().zip(self.cells) {
            *pair = [c as u16, (c >> 16) as u16];
        }
        Some(end)
    }

    /// The first entry of `w` and the words behind it; `None` for words that are no entry.
    fn take(w: &[u16]) -> Option<(Self, &[u16])> {
        let (&[lo, hi, n], rest) = w.split_first_chunk::<KEPT_HEAD>()?;
        let mut k = Self {
            obj: u32::from(lo) | u32::from(hi) << 16,
            attacks: n & KEPT_ATTACKS != 0,
            n: (n & !KEPT_ATTACKS) as u8,
            ..Self::NONE
        };
        let held = usize::from(k.n).min(MAX_CELLS);
        let (cells, rest) = rest.split_at_checked(2 * held)?;
        for (c, pair) in k.cells.iter_mut().zip(cells.as_chunks::<2>().0) {
            *c = u32::from(pair[0]) | u32::from(pair[1]) << 16;
        }
        (k.obj != 0 && k.n != 0 && n & !(KEPT_ATTACKS | 0xff) == 0).then_some((k, rest))
    }

    /// The entry of object `obj` in tail `w`.
    fn find(mut w: &[u16], obj: u32) -> Result<Option<Self>, EmitError> {
        while !w.is_empty() {
            let (k, rest) = Self::take(w).ok_or(EmitError::BadOperand(K::TriggerPend))?;
            if k.obj == obj {
                return Ok(Some(k));
            }
            w = rest;
        }
        Ok(None)
    }

    fn held(&self) -> &[u32] {
        self.cells.get(..usize::from(self.n)).unwrap_or(&[])
    }
}

/// The counter cell in the spare words of a `FACTS` entry that holds one, else 0.
fn packed(e: &LkiSpill) -> u32 {
    match e.items.get(WORDS..) {
        Some(&[lo, hi]) if e.kind == lki_spill_kind::FACTS && usize::from(e.count) > WORDS => {
            u32::from(lo) | u32::from(hi) << 16
        }
        _ => 0,
    }
}

/// The counter cells (`kind 8 | n 24`) LKI row `l` holds in the store's `spill` pool, one for
/// each kind the object had as it left, and how many (CR 122.2, 608.2h).
pub fn lki_row_cells(l: &Lki, spill: &[LkiSpill]) -> ([u32; MAX_CELLS], usize) {
    let mut out = [0u32; MAX_CELLS];
    let mut n = 0usize;
    let mut put = |c: u32| {
        if c != 0
            && let Some(d) = out.get_mut(n)
        {
            *d = c;
            n += 1;
        }
    };
    let (mut at, mut steps) = (chain_head(l), 0usize);
    while let Some(e) = spill.get(usize::from(at)).filter(|_| steps <= spill.len()) {
        put(packed(e));
        if e.kind == lki_spill_kind::COUNTERS {
            for pair in e.items.as_chunks::<2>().0.iter().take(usize::from(e.count)) {
                put(u32::from(pair[0]) | u32::from(pair[1]) << 16);
            }
        }
        at = e.next;
        steps += 1;
    }
    (out, n)
}

/// A row a `TriggerPend` holds: the row, whether the fold makes it, its object, and whether the
/// fold gives it a facts entry.
pub(in crate::event::emit) type KeptRow = (usize, bool, u32, bool);

/// The counters a `TriggerPend` row carries behind its other words, which end at `next`: `c` words
/// of them, 0 for nearly every row.
#[inline]
pub(in crate::event::emit) fn kept_tail<'a>(
    ev: &Event,
    words: &'a [u16],
    next: usize,
) -> Result<&'a [u16], EmitError> {
    match ev.c() as usize {
        0 => Ok(&[]),
        n => words
            .get(next..next.saturating_add(n))
            .ok_or(EmitError::BadOperand(K::TriggerPend)),
    }
}

/// The [`KeptRow`] of a row planned for an image, `None` when there is none or it is not `own`
/// but the row of the image before it.
#[inline]
pub(in crate::event::emit) fn kept_row(
    plan: Option<(usize, bool)>,
    (img, facts): (&Option<[u8; Lki::SIZE]>, Option<u64>),
    own: bool,
) -> Option<KeptRow> {
    let (row, fresh) = plan.filter(|_| own)?;
    let facts = facts.is_some_and(|w| w != 0);
    Some((row, fresh, image_old(img.as_ref()?), facts))
}

impl<B: MarkOps> Regions<'_, B> {
    /// [`Self::kept_save_one`] of each of `rows`; nothing when the event has no tail.
    #[inline(always)]
    pub(in crate::event::emit) fn kept_save<I: Iterator<Item = KeptRow>>(
        &mut self,
        s: &mut Spills,
        tail: &[u16],
        rows: impl FnOnce() -> I,
        ev: u16,
    ) -> Result<(), EmitError> {
        if tail.is_empty() {
            return Ok(());
        }
        rows().try_for_each(|at| self.kept_save_one(s, tail, at, ev))
    }

    /// [`Self::kept_put_one`] of each of `rows`; nothing when the event has no tail.
    #[inline(always)]
    pub(in crate::event::emit) fn kept_put<I: Iterator<Item = KeptRow>>(
        &mut self,
        s: &mut Spills,
        tail: &[u16],
        rows: impl FnOnce() -> I,
    ) {
        if !tail.is_empty() {
            rows().for_each(|at| self.kept_put_one(s, tail, at));
        }
    }

    /// The last entry of the chain that starts at `head`, `END` for none.
    pub(super) fn spill_last(&self, head: u16) -> u16 {
        let (mut last, mut steps) = (head, 0usize);
        while let Some(e) = self
            .lki_spill
            .get(usize::from(last))
            .filter(|e| last != END && e.next != END && steps < MAX_SPILL)
        {
            last = e.next;
            steps += 1;
        }
        last
    }

    /// Whether the `FACTS` entry at the head of row `row` has its spare words free.
    fn spare(&self, row: usize) -> bool {
        self.lki
            .get(row)
            .and_then(|l| self.lki_spill.get(usize::from(chain_head(l))))
            .is_some_and(|e| {
                e.kind == lki_spill_kind::FACTS
                    && usize::from(e.count) == WORDS
                    && e.items.get(WORDS..) == Some(&[0, 0])
            })
    }

    /// Whether row `row`, not made by this fold, has its counters already.
    fn counted(&self, row: usize) -> bool {
        self.lki
            .get(row)
            .is_some_and(|l| lki_row_cells(l, self.lki_spill).1 != 0)
    }

    /// Plans and journals what [`Self::kept_put_one`] writes on `at` from tail `tail`. Called for
    /// every row of the fold before the first write, in the order of the puts.
    #[cold]
    #[inline(never)]
    fn kept_save_one(
        &mut self,
        s: &mut Spills,
        tail: &[u16],
        (row, fresh, obj, facts): KeptRow,
        ev: u16,
    ) -> Result<(), EmitError> {
        let Some(k) = KeptCells::find(tail, obj)? else {
            return Ok(());
        };
        if usize::from(k.n) > MAX_CELLS {
            return Err(pool_full());
        }
        if !fresh && self.counted(row) {
            return Ok(());
        }
        let spare = if fresh { facts } else { self.spare(row) };
        let own = usize::from(spare && !k.attacks);
        if !fresh && self.mb.is_open() {
            let l = *self.lki.get(row).ok_or_else(pool_full)?;
            self.save_row::<{ region::LKI }>(target::LKI, Lki::SIZE * row, &lki_to_bytes(&l), ev)?;
            let head = chain_head(&l);
            let last = self.spill_last(head);
            for id in [head, last] {
                if let Some(b) = self.lki_spill.get(usize::from(id)).map(entry_to_bytes) {
                    let off = LkiSpill::SIZE * usize::from(id);
                    self.save::<{ region::LKI }>(target::LKI_SPILL, off, &b, ev)?;
                }
            }
        }
        let need = (usize::from(k.n) - own).div_ceil(CELLS_PER_ENTRY);
        self.spill_reserve(s, need, ev)
    }

    /// Writes the counters tail `tail` has for the object of row `row`, which the fold holds.
    #[cold]
    #[inline(never)]
    fn kept_put_one(&mut self, s: &mut Spills, tail: &[u16], (row, fresh, obj, _): KeptRow) {
        let Ok(Some(k)) = KeptCells::find(tail, obj) else {
            return;
        };
        if !fresh && self.counted(row) {
            return;
        }
        let head = self.lki.get(row).map_or(END, chain_head);
        let mut cells = k.held();
        if !k.attacks
            && self.spare(row)
            && let Some((&first, rest)) = cells.split_first()
            && let Some(e) = self.lki_spill.get_mut(usize::from(head))
            && let Some(at) = e.items.get_mut(WORDS..)
        {
            at.copy_from_slice(&[first as u16, (first >> 16) as u16]);
            e.count = WORDS as u8 + 1;
            cells = rest;
        }
        let first = self.chain_cells(s, head, cells);
        if head == END
            && first != END
            && let Some(l) = self.lki.get_mut(row)
            && let Some(at) = l.chars_copy.get_mut(SPILL..SPILL + 2)
        {
            at.copy_from_slice(&(first + 1).to_le_bytes());
        }
    }
}
