//! `derived`'s dirty bits and generations, as `emit` sees them (03, D11).

use crate::event::EventKind;
use crate::event::facet::{self, FacetSet};

mod reads;
mod take;

pub use reads::{ANY_READ, CHARS_READS, SEAT_ONLY_READS, STALES, VIEW_READS, stale_of};

/// View generations in `derived` (16, after the 64 facet generations; D11).
pub const VIEWS: usize = 16;

/// The view-generation word that holds the **fresh mask** (03 "Incremental
/// behaviour", 14 "Incremental behaviour"): bit `v` set means view `v` was
/// fresh at its last pull and no facet it reads has been bumped since. Every
/// [`DerivedRegions::bump`] clears the bits of the views that read a bumped
/// facet; a zeroed `derived` (a new epoch, a blob import) has no bit set, so
/// every view is re-checked. It is a cache of "nothing to do", never a
/// generation: the decision tag and the stamps never read it. Bits 8 to 15
/// are the **rebuild owed** bits, one per view: a view whose refresh failed
/// may have left its region half written, so its next pull rebuilds it in
/// full; `bump`, `unfresh` and `set_fresh` never touch them.
pub const FRESH_WORD: usize = VIEWS - 1;

/// The view-generation word that counts **record writes** (06 "Incremental
/// behaviour", quiet refresh): one more each time `emit` folds a `CeAdd` or
/// a `CeEnd` and each time rollback restores a `ce` record, its free mask, a
/// locked set or the locked free mask. It is the `ce` view's only signal
/// that the effect records moved (the `CE` facet itself is in every zone
/// move's write-set). Only goes up (D11); a zeroed `derived` starts it at 0.
/// `gx-view`'s `derive::CE_RECORDS` is this word.
pub const CE_RECORDS: usize = 10;

/// The view-generation word that holds `derived`'s **slot high-water mark**
/// (01 "Slot high-water mark", 14 "Capacity fixed, cost follows use"): one
/// past the highest slot whose dirty mask, summary bits, `chars` entry or
/// view rows were ever written in this `derived`. It only goes up (D11):
/// every slot marking raises it ([`DerivedRegions::set_dirty_slot`]) and a
/// pull raises it to the store's mark ([`DerivedRegions::raise_high`]), so
/// it is at least the store's mark. Rollback lowers the store's mark, never
/// this one: the rows a rolled-back slot left are still re-tested. Every
/// slot-sized walk over `derived` runs to it, and every slot-indexed byte at
/// or past it is still zero, as in [`EmitDerived::ZERO`](super::EmitDerived).
pub const SLOT_HIGH: usize = 14;

/// Views with an owed set (03 "Incremental behaviour"): `trig_index`,
/// `repl_index` and `sba_cand`, the views a game may leave unpulled for many
/// refreshes of `chars`, and whose refresh tests a changed slot, not S.
pub const OWED_VIEWS: usize = 3;

/// The slot facets of each owed view's refresh, by owed index (0 `trig_index`,
/// 1 `repl_index`, 2 `sba_cand`; gx-view's `SPECS` asserts they equal the views' slot
/// inputs). A take that clears one of them from a slot records the slot in
/// that view's owed set, so the taker need not wait for the view.
pub const OWED_READS: [FacetSet; OWED_VIEWS] = [
    facet::ZONE | facet::INCARNATION | facet::CHARS_BASE | facet::PHASING | facet::FACE_DOWN,
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::DESIGNATION
        | facet::LINK
        | facet::CONTROLLER
        | facet::COUNTERS,
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::DAMAGE
        | facet::DEATHTOUCHED
        | facet::COUNTERS
        | facet::CONTROLLER
        | facet::PHASING
        | facet::ATTACH
        | facet::TIMESTAMP
        | facet::DESIGNATION,
];

/// The fresh-mask bit of each owed view (`trig_index` 2, `repl_index` 3,
/// `sba_cand` 4: the view ids). A view fresh at a take wrote down every
/// dirty bit it reads at its last refresh, so the take owes it nothing.
const OWED_FRESH: [u32; OWED_VIEWS] = [1 << 2, 1 << 3, 1 << 4];

/// Every facet some owed view reads on slots.
const ANY_OWED: FacetSet = OWED_READS[0] | OWED_READS[1] | OWED_READS[2];

/// Combined fresh-mask bits for every owed view.
const ALL_OWED_FRESH: u32 = OWED_FRESH[0] | OWED_FRESH[1] | OWED_FRESH[2];

const _: () = assert!(OWED_VIEWS == 3);
const _: () = assert!(CHARS_READS & !ANY_READ == 0);

/// The kinds whose `CONTROL` write is the set sweep's alone.
const SWEEP_FREE_CONTROL: u128 = EventKind::ZoneMove.mask()
    | EventKind::Draw.mask()
    | EventKind::Shuffle.mask()
    | EventKind::LibraryRandomBottom.mask()
    | EventKind::PushSpell.mask()
    | EventKind::PushAbility.mask()
    | EventKind::PopStack.mask()
    | EventKind::CopyStack.mask();

/// The kinds whose `COMBAT` write is conditional: `StepBegin` writes it only
/// when the beginning of combat step clears an earlier combat's header
/// (CR 507.1). Without that clear `emit` drops `COMBAT` from the bump, so the
/// views keyed on it stay fresh across the other steps (bumping it on
/// every step made them recompute on every transition).
const COND_COMBAT: u128 = EventKind::StepBegin.mask();

/// `TriggerPend` writes `STACK` only when it allocates an event-group run in
/// `targets` (CR 603.2c): without a group it leaves `chars` fresh.
const COND_STACK: u128 = EventKind::TriggerPend.mask();

/// `Designate` and `Undesignate` write `SEAT_MARKS` alone when they set or
/// clear a seat's commander pending-return bit (`CMDR_RETURN`, CR 903.9a,
/// 704.6d): bytes only `sba_cand` reads ([`Event::marks_only`]).
const COND_MARKS: u128 = EventKind::Designate.mask() | EventKind::Undesignate.mask();

/// `TriggerPut` writes `DESIGNATION` only when the ability it puts names a player in its
/// facts word (CR 603.2, 508.5): a drop, and a put of any other trigger, leave it alone.
const COND_FACTS: u128 = EventKind::TriggerPut.mask();

/// Write-set narrowing tags, indexed by ordinal (one byte load per event,
/// avoiding a 128-bit shift and internal-kind check on the hot path).
const TAG_NONE: u8 = 0;
const TAG_SWEEP: u8 = 1;
const TAG_COMBAT: u8 = 2;
const TAG_STACK: u8 = 3;
const TAG_MARKS: u8 = 4;
const TAG_FACTS: u8 = 5;

const NARROW_TAG: [u8; 256] = {
    let mut t = [TAG_NONE; 256];
    let mut out: &mut [u8] = &mut t;
    let mut i = 0u32;
    while let [o, tail @ ..] = out {
        if i < 128 {
            let bit = 1u128 << i;
            if SWEEP_FREE_CONTROL & bit != 0 {
                *o = TAG_SWEEP;
            } else if COND_COMBAT & bit != 0 {
                *o = TAG_COMBAT;
            } else if COND_STACK & bit != 0 {
                *o = TAG_STACK;
            } else if COND_MARKS & bit != 0 {
                *o = TAG_MARKS;
            } else if COND_FACTS & bit != 0 {
                *o = TAG_FACTS;
            }
        }
        i += 1;
        out = tail;
    }
    t
};

/// `StepBegin`'s stale views with no header clear.
const STEP_QUIET_STALE: u32 = stale_of(EventKind::StepBegin.writes() & !facet::COMBAT);

/// `TriggerPend`'s stale views with no event-group allocation.
const PEND_QUIET_STALE: u32 = stale_of(EventKind::TriggerPend.writes() & !facet::STACK);

/// `TriggerPut`'s stale views when it writes no facts word.
const PUT_QUIET_STALE: u32 = stale_of(EventKind::TriggerPut.writes() & !facet::DESIGNATION);

/// A pending-return designation's stale views: only `sba_cand` reads `SEAT_MARKS`.
const MARKS_STALE: u32 = stale_of(facet::SEAT_MARKS);

/// The facets `emit` bumps for `kind` and the views they make stale, from
/// the kind's write-set `w` and what its fold did: `CONTROL` only when the
/// set sweep ran (02 "Set registers": with no sweep neither its generation,
/// the decision tag, nor its dirty bits move), `StepBegin`'s `COMBAT` only
/// when it cleared the combat header, and `TriggerPend`'s `STACK` only when
/// it wrote an event-group run, `Designate` and `Undesignate` of a seat's
/// pending-return bit write `SEAT_MARKS` alone, and a move writes
/// `SEAT_MARKS` only when its fold changed a seat's marks (a commander's
/// pending-return bit, a draw from an empty library): both are `marks`, which
/// the fold sets, as it does for a `TriggerPut` that writes a facts word (`DESIGNATION`).
#[inline]
pub(super) fn narrow(
    kind: EventKind,
    w: FacetSet,
    swept: bool,
    combat: bool,
    group: bool,
    marks: bool,
    shields: bool,
) -> (FacetSet, u32) {
    let stale = STALES.get(kind as usize).copied().unwrap_or(u32::MAX);
    match NARROW_TAG.get(kind as usize).copied().unwrap_or(TAG_NONE) {
        TAG_NONE => (w, stale),
        TAG_SWEEP => {
            // `CONTROL` is no view's input, `SEAT_MARKS` only `sba_cand`'s, and
            // `SHIELDS` only `repl_index`'s, both of which every move's `ZONE`
            // already stales, so the kind's `STALES` row is exact for the
            // stripped write-set too (asserted below).
            let w = if swept { w } else { w & !facet::CONTROL };
            let w = if marks { w } else { w & !facet::SEAT_MARKS };
            (if shields { w } else { w & !facet::SHIELDS }, stale)
        }
        TAG_COMBAT if !combat => (w & !facet::COMBAT, STEP_QUIET_STALE),
        TAG_STACK if !group => (w & !facet::STACK, PEND_QUIET_STALE),
        TAG_FACTS if !marks => (w & !facet::DESIGNATION, PUT_QUIET_STALE),
        TAG_MARKS if marks => (facet::SEAT_MARKS, MARKS_STALE),
        _ => (w, stale),
    }
}

// No view reads `CONTROL`, so `emit` dropping it from a write-set (no set
// sweep) leaves [`STALES`] exact; frame and decision writes keep views fresh.
const _: () = assert!(stale_of(facet::CONTROL) == 0);
const _: () = assert!(
    stale_of(EventKind::ZoneMove.writes() & !facet::SEAT_MARKS)
        == stale_of(EventKind::ZoneMove.writes())
);
const _: () = assert!(
    stale_of(EventKind::ZoneMove.writes() & !facet::SHIELDS)
        == stale_of(EventKind::ZoneMove.writes())
);
const _: () = assert!(stale_of(EventKind::FrameSet.writes()) == 0);

/// `derived`'s dirty bits and generations (03, D11).
pub struct DerivedRegions<'a> {
    /// u64 facet masks, LE: slots `0..S`, then seats.
    pub dirty: &'a mut [u8],
    /// u32 generations, LE: 64 facets, then 16 views.
    pub generations: &'a mut [u8],
    /// Slot summaries (01 ledger): the dirty summary (S bits: a slot whose
    /// mask may hold an [`ANY_READ`] facet), then the `chars` moves (S bits:
    /// a slot whose `chars` entry changed since `sba_cand`'s last refresh),
    /// then one owed set per [`OWED_VIEWS`] view (S bits each), then `chars`'
    /// own dirty summary ([`CHARS_SET`]: a slot whose mask may hold a
    /// [`CHARS_READS`] facet).
    pub marks: &'a mut [u8],
    /// Byte offset of `chars`' own dirty summary in `marks`
    /// ([`Self::chars_marks_at`]), held so a slot marking does no `s`
    /// arithmetic.
    pub chars_at: usize,
    /// Slot count S.
    pub s: usize,
}

impl DerivedRegions<'_> {
    /// Index of the `chars` dirty summary in `marks`, after the shared dirty
    /// summary, the `chars` moves and the three owed sets (01 ledger).
    pub const CHARS_SET: usize = 5;

    /// Byte offset of the `chars` dirty summary in `marks` at S slots, the
    /// one constant a marking needs (a marking is the hottest write in
    /// `emit`; `self.s` arithmetic there is not free).
    pub const fn chars_marks_at(s: usize) -> usize {
        Self::CHARS_SET * (s / 8)
    }

    #[inline]
    pub(super) fn or_mask(&mut self, i: usize, f: FacetSet) {
        if let Some(w) = self.dirty.as_chunks_mut::<8>().0.get_mut(i) {
            *w = (u64::from_le_bytes(*w) | f).to_le_bytes();
        }
    }
    #[inline]
    pub(super) fn mask(&self, i: usize) -> FacetSet {
        self.dirty
            .as_chunks::<8>()
            .0
            .get(i)
            .map_or(0, |w| u64::from_le_bytes(*w))
    }
    /// Sets dirty facets `f` of slot `slot`: **the** slot marking function
    /// (`emit`, rollback, the scenario engine). It ORs the slot's mask and,
    /// when `f` meets a view's inputs, the slot's dirty-summary bit (03
    /// "Incremental behaviour"). Nothing else may set a slot's mask bits.
    /// Its signature is stable: rollback's offset-to-facet table calls it.
    /// Facets views read only on seats ([`SEAT_ONLY_READS`]) are not kept in
    /// a slot mask: no reader tests them there, and a slot holding one would
    /// stay in the summary until some take cleared it, which none does.
    #[inline]
    pub fn set_dirty_slot(&mut self, slot: usize, f: FacetSet) {
        if slot >= self.s {
            return;
        }
        let f = f & !SEAT_ONLY_READS;
        // One compare per marking: a slot past the mark raises it (SLOT_HIGH).
        // The raw word, not `high()`: `slot < s` here, and a raw mark at or
        // past S can never be raised by a slot below S, so the clamp is moot.
        if slot >= self.generation(64 + SLOT_HIGH) as usize {
            self.set_generation(64 + SLOT_HIGH, slot as u32 + 1);
        }
        if let Some(w) = self.dirty.as_chunks_mut::<8>().0.get_mut(slot) {
            *w = (u64::from_le_bytes(*w) | f).to_le_bytes();
        }
        // Only a marking that meets [`ANY_READ`] sets the summary bit: the
        // summary is a superset of the slots whose mask holds a facet some
        // view reads, and every reader tests a slot's mask against its own
        // read-set (a subset of `ANY_READ`) before acting on it, so a slot
        // marked only in facets no view reads (a draw's `ORDER`, `KNOWN` and
        // tallies on every library card) is one every reader skips. Leaving
        // its bit clear spares each summary walk (the quiet tests, the
        // takes, `sba_cand`'s re-test) a pass over the library until a take
        // clears it.
        let (marks, chars_at) = (&mut *self.marks, self.chars_at);
        let (byte, bit) = (slot / 8, 1u8 << (slot % 8));
        if f & ANY_READ != 0
            && let Some(b) = marks.get_mut(byte)
        {
            *b |= bit;
        }
        // The `chars` summary names only the slots `chars` has a facet to read
        // in: one test per marking, and a `chars` refresh walks it, not the
        // shared set (06 "Incremental behaviour").
        if f & CHARS_READS != 0
            && let Some(b) = marks.get_mut(chars_at + byte)
        {
            *b |= bit;
        }
    }
    #[inline]
    fn put_mark(&mut self, bit: usize, on: bool) {
        if let Some(b) = self.marks.get_mut(bit / 8) {
            if on {
                *b |= 1 << (bit % 8);
            } else {
                *b &= !(1 << (bit % 8));
            }
        }
    }
    /// The 64-bit word `k` of a mark bitmap at byte `at`.
    #[inline]
    fn mark_word(&self, at: usize, k: usize) -> u64 {
        self.marks
            .get(at..)
            .and_then(|s| s.as_chunks::<8>().0.get(k))
            .map_or(0, |w| u64::from_le_bytes(*w))
    }
    #[inline]
    fn set_mark_word(&mut self, at: usize, k: usize, v: u64) {
        if let Some(w) = self
            .marks
            .get_mut(at..)
            .and_then(|s| s.as_chunks_mut::<8>().0.get_mut(k))
        {
            *w = v.to_le_bytes();
        }
    }
    /// The slot high-water mark ([`SLOT_HIGH`]), at most S: no slot at or
    /// past it was ever marked or built in this `derived`.
    #[inline]
    pub fn high(&self) -> usize {
        (self.generation(64 + SLOT_HIGH) as usize).min(self.s)
    }
    /// Raises the slot high-water mark to `h` (the store's mark, at a pull):
    /// never lowers it (D11).
    #[inline]
    pub fn raise_high(&mut self, h: usize) {
        let h = h.min(self.s);
        if h > self.high() {
            self.set_generation(64 + SLOT_HIGH, h as u32);
        }
    }
    /// Words of 64 slots in a slot bitmap up to the slot high-water mark:
    /// every summary and `chars`-moves walk runs to it, not to S/64 (a word
    /// past it is zero; [`SLOT_HIGH`]).
    #[inline]
    pub fn slot_words(&self) -> usize {
        self.high().div_ceil(64)
    }
    /// Dirty-summary word `k`: bit `b` set when slot `64k + b` may hold a
    /// dirty facet some view reads (a superset; 03 "Incremental behaviour").
    #[inline]
    pub fn summary_word(&self, k: usize) -> u64 {
        self.mark_word(0, k)
    }
    /// `chars` dirty-summary word `k` ([`CHARS_SET`]): bit `b` set when slot
    /// `64k + b` may hold a dirty facet [`CHARS_READS`] names (a superset, and
    /// a subset of [`Self::summary_word`]; 06 "Incremental behaviour").
    #[inline]
    pub fn chars_summary_word(&self, k: usize) -> u64 {
        self.mark_word(self.chars_at, k)
    }
    /// Records that slot `slot`'s `chars` entry changed (06, 09).
    #[inline]
    pub fn set_chars_moved(&mut self, slot: usize) {
        if slot < self.s {
            self.put_mark(self.s + slot, true);
        }
    }
    /// Records every slot as `chars`-moved (a `chars` rebuilt from zero).
    #[inline]
    pub fn set_all_chars_moved(&mut self) {
        let (at, hi) = (self.s / 8, self.high());
        if let Some(b) = self.marks.get_mut(at..at + hi / 8) {
            b.fill(0xff);
        }
        // The partial byte at the mark: bits below it only (SLOT_HIGH).
        if hi % 8 != 0
            && let Some(b) = self.marks.get_mut(at + hi / 8)
        {
            *b |= (1u8 << (hi % 8)) - 1;
        }
    }
    /// Takes `chars`-moves word `k`: returns it and clears it (09).
    #[inline]
    pub fn take_chars_moved(&mut self, k: usize) -> u64 {
        let at = self.s / 8;
        let w = self.mark_word(at, k);
        if w != 0 {
            self.set_mark_word(at, k, 0);
        }
        w
    }
    /// Bit offset of owed view `which`'s set in `marks`: the sets follow the
    /// dirty summary and the `chars` moves.
    #[inline]
    fn owed_at(&self, which: usize) -> usize {
        (2 + which) * self.s
    }
    /// Records that slot `slot` changed in a way owed view `which` has not
    /// yet read (a take that cleared a dirty bit it reads, or a `chars` entry
    /// whose abilities were lost or restored).
    #[inline]
    pub fn set_owed(&mut self, which: usize, slot: usize) {
        if which < OWED_VIEWS && slot < self.s {
            self.put_mark(self.owed_at(which) + slot, true);
        }
    }
    /// Records every slot below the high-water mark as owed to view `which`.
    pub fn set_all_owed(&mut self, which: usize) {
        if which >= OWED_VIEWS {
            return;
        }
        let (at, hi) = (self.owed_at(which) / 8, self.high());
        if let Some(b) = self.marks.get_mut(at..at + hi / 8) {
            b.fill(0xff);
        }
        if hi % 8 != 0
            && let Some(b) = self.marks.get_mut(at + hi / 8)
        {
            *b |= (1u8 << (hi % 8)) - 1;
        }
    }
    /// Owed set word `k` of view `which`: bit `b` set when slot `64k + b`
    /// changed since the view last read its owed set.
    #[inline]
    pub fn owed_word(&self, which: usize, k: usize) -> u64 {
        if which < OWED_VIEWS {
            self.mark_word(self.owed_at(which) / 8, k)
        } else {
            0
        }
    }
    /// Empties view `which`'s owed set (after a refresh that read it).
    #[inline]
    pub fn clear_owed(&mut self, which: usize) {
        if which >= OWED_VIEWS {
            return;
        }
        let n = self.slot_words();
        let at = self.owed_at(which) / 8;
        if let Some(words) = self.marks.get_mut(at..).map(|s| s.as_chunks_mut::<8>().0) {
            for w in words.iter_mut().take(n) {
                if *w != [0; 8] {
                    *w = [0; 8];
                }
            }
        }
    }
    /// Records slot `(byte, bit)` in the owed set of each stale owed view that
    /// reads a facet of `took` (the dirty bits a take cleared).
    #[inline(always)]
    fn owe_slot(&mut self, byte: usize, bit: u8, took: FacetSet) {
        let stale = !self.fresh() & ALL_OWED_FRESH;
        if stale == 0 {
            return;
        }
        let stride = self.s >> 3;
        let base = (stride << 1) + byte;
        if stale & OWED_FRESH[0] != 0
            && took & OWED_READS[0] != 0
            && let Some(b) = self.marks.get_mut(base)
        {
            *b |= bit;
        }
        if stale & OWED_FRESH[1] != 0
            && took & OWED_READS[1] != 0
            && let Some(b) = self.marks.get_mut(base + stride)
        {
            *b |= bit;
        }
        if stale & OWED_FRESH[2] != 0
            && took & OWED_READS[2] != 0
            && let Some(b) = self.marks.get_mut(base + (stride << 1))
        {
            *b |= bit;
        }
    }
    /// Sets dirty facets `f` of seat `seat`.
    #[inline]
    pub fn set_dirty_seat(&mut self, seat: usize, f: FacetSet) {
        self.or_mask(self.s + seat, f);
    }
    /// Slot `slot`'s dirty facets.
    #[inline]
    pub fn dirty_slot(&self, slot: usize) -> FacetSet {
        self.mask(slot)
    }
    /// Seat `seat`'s dirty facets.
    #[inline]
    pub fn dirty_seat(&self, seat: usize) -> FacetSet {
        self.mask(self.s + seat)
    }
    /// Facet bit `bit`'s generation.
    #[inline]
    pub fn generation(&self, bit: usize) -> u32 {
        self.generations
            .as_chunks::<4>()
            .0
            .get(bit)
            .map_or(0, |w| u32::from_le_bytes(*w))
    }
    #[inline]
    fn set_generation(&mut self, bit: usize, g: u32) {
        if let Some(w) = self.generations.as_chunks_mut::<4>().0.get_mut(bit) {
            *w = g.to_le_bytes();
        }
    }
    /// Puts the `CONTROL` generation back to `was` after a trial that was undone whole (03
    /// "Savepoints"): the control bytes are what they were at `was`, no view reads that facet
    /// (`gx-view` asserts it), and a trial poses no decision, so nothing was stored under a number
    /// in between. No other generation may ever go back: views and memos are keyed by them (D11).
    pub fn put_back_control(&mut self, was: u32) {
        self.set_generation(facet::CONTROL.trailing_zeros() as usize, was);
    }
    /// Puts the generation of the facet at `bit` back, which is wrong: for the test that shows it
    /// ([`crate::mutant::trial::Wrong`]).
    #[cfg(debug_assertions)]
    pub fn put_back_wrongly(&mut self, bit: usize, was: u32) {
        self.set_generation(bit, was);
    }
    /// Clears facets `f` of slot `slot` and returns the ones that were set:
    /// a view consumes the dirty bits it refreshed from (03 "Incremental behaviour").
    #[inline(always)]
    pub fn take_slot(&mut self, slot: usize, f: FacetSet) -> FacetSet {
        if f == 0 || slot >= self.s {
            return 0;
        }
        debug_assert!(self.s.is_multiple_of(8));
        let Some(cell) = self.dirty.as_chunks_mut::<8>().0.get_mut(slot) else {
            return 0;
        };
        let had = u64::from_le_bytes(*cell);
        let took = had & f;
        if took == 0 {
            return 0;
        }
        let left = had & !f;
        *cell = left.to_le_bytes();
        let (byte, bit) = (slot >> 3, 1u8 << (slot & 7));
        // A view that reads a bit taken here, and has not looked at the slot
        // yet, is owed it (03 "Incremental behaviour").
        if took & ANY_OWED != 0 {
            self.owe_slot(byte, bit, took);
        }
        // A slot whose mask keeps no facet a view reads leaves the summary;
        // `CHARS_READS` is a subset of `ANY_READ`.
        if left & ANY_READ == 0 {
            if let Some(b) = self.marks.get_mut(byte) {
                *b &= !bit;
            }
            if let Some(b) = self.marks.get_mut(self.chars_at + byte) {
                *b &= !bit;
            }
        } else if left & CHARS_READS == 0
            && let Some(b) = self.marks.get_mut(self.chars_at + byte)
        {
            *b &= !bit;
        }
        took
    }
    /// Clears facets `f` of seat `seat` and returns the ones that were set.
    #[inline]
    pub fn take_seat(&mut self, seat: usize, f: FacetSet) -> FacetSet {
        if f == 0 {
            return 0;
        }
        let Some(cell) = self.dirty.as_chunks_mut::<8>().0.get_mut(self.s + seat) else {
            return 0;
        };
        let had = u64::from_le_bytes(*cell);
        let took = had & f;
        if took != 0 {
            *cell = (had & !f).to_le_bytes();
        }
        took
    }
    /// Clears facets `f` on every slot and seat (a view that rebuilt in full).
    #[inline]
    pub fn clear_all(&mut self, f: FacetSet) {
        // Slots up to the mark, then the seats: a slot past the mark has
        // no bit set (SLOT_HIGH).
        let (s, hi) = (self.s, self.high());
        let chunks = self.dirty.as_chunks_mut::<8>().0;
        let (slots, seats) = chunks.split_at_mut(s.min(chunks.len()));
        for w in slots.iter_mut().take(hi) {
            *w = (u64::from_le_bytes(*w) & !f).to_le_bytes();
        }
        for w in seats.iter_mut() {
            *w = (u64::from_le_bytes(*w) & !f).to_le_bytes();
        }
        // Every owed view that reads a cleared facet is owed every slot.
        for (which, reads) in OWED_READS.iter().enumerate() {
            if f & reads != 0 {
                self.set_all_owed(which);
            }
        }
        for si in 0..hi {
            let left = self.mask(si);
            if left & ANY_READ == 0 {
                self.put_mark(si, false);
            }
            if left & CHARS_READS == 0 {
                self.put_mark(8 * self.chars_at + si, false);
            }
        }
    }
    /// View `v`'s generation (16 views after the 64 facets, D11).
    #[inline]
    pub fn view_generation(&self, v: usize) -> u32 {
        if v >= VIEWS {
            return 0;
        }
        self.generation(64 + v)
    }
    /// One more generation for view `v` (0 to 15), after it refreshed; never down (D11).
    #[inline]
    pub fn bump_view(&mut self, v: usize) {
        if v >= VIEWS {
            return;
        }
        let g = self.generation(64 + v).wrapping_add(1);
        self.set_generation(64 + v, g);
    }
    /// One more record write ([`CE_RECORDS`]).
    #[inline]
    pub fn bump_ce_records(&mut self) {
        self.bump_view(CE_RECORDS);
    }
    /// The whole fresh word ([`FRESH_WORD`]): the eight view bits [`Self::fresh`]
    /// returns, the rebuild-owed bits and [`Self::DYN`], which `gx-view`'s
    /// `is_fresh` and `fresh_by_mask` both read.
    #[inline]
    pub fn fresh_mask(&self) -> u32 {
        self.generation(64 + FRESH_WORD)
    }
    /// The fresh mask ([`FRESH_WORD`]): one bit per view.
    #[inline]
    pub fn fresh(&self) -> u32 {
        self.fresh_mask() & 0xFF
    }
    /// True if view `v`'s last refresh failed, so its next pull rebuilds it
    /// in full (D4, D11).
    #[inline]
    pub fn rebuild_owed(&self, v: usize) -> bool {
        v < 8 && self.generation(64 + FRESH_WORD) & (0x100 << v) != 0
    }
    /// Records that view `v`'s region may be half written.
    #[inline]
    pub fn owe_rebuild(&mut self, v: usize) {
        if v < 8 {
            let w = self.generation(64 + FRESH_WORD);
            self.set_generation(64 + FRESH_WORD, w | (0x100 << v));
        }
    }
    /// Records that view `v` was rebuilt or refreshed whole.
    #[inline]
    pub fn rebuilt(&mut self, v: usize) {
        if v < 8 {
            let w = self.generation(64 + FRESH_WORD);
            if w & (0x100 << v) != 0 {
                self.set_generation(64 + FRESH_WORD, w & !(0x100 << v));
            }
        }
    }
    /// Replaces the fresh mask: `gx-view`'s pull sets the bits of the views
    /// it found or made fresh and clears their dependents' (D4). The rebuild
    /// owed bits and [`Self::DYN`] are kept.
    #[inline]
    pub fn set_fresh(&mut self, m: u32) {
        let keep = self.generation(64 + FRESH_WORD) & 0x1_FF00;
        self.set_generation(64 + FRESH_WORD, keep | (m & 0xFF));
    }
    /// The fresh-mask bit a `ce` build sets when it recorded a dynamic static
    /// condition (gx-view's `ce::head::special::DYNAMIC`, CR 611.3a): the
    /// pull reads it with the mask word it already loads, and such a program
    /// never takes the fast path (a condition may read a facet no stamp
    /// carries, a seat's `LIFE`).
    pub const DYN: u32 = 1 << 16;
    /// Records whether the last `ce` build held a dynamic static condition.
    #[inline]
    pub fn set_dyn(&mut self, on: bool) {
        let w = self.generation(64 + FRESH_WORD);
        let w = if on { w | Self::DYN } else { w & !Self::DYN };
        self.set_generation(64 + FRESH_WORD, w);
    }
    /// Clears the fresh bits `views`.
    #[inline]
    pub fn unfresh(&mut self, views: u32) {
        let m = self.fresh();
        if m & views != 0 {
            self.set_fresh(m & !views);
        }
    }
    /// One more generation for every facet in `f`, and every view reading
    /// one of them leaves the fresh mask. Generations only go up within a
    /// game epoch (D11); a u32 wraps after 2^32 bumps of one facet.
    #[inline]
    pub fn bump(&mut self, f: FacetSet) {
        // Coarse on purpose: a bump outside `emit` (rollback, a test) that
        // meets any view's reads clears the whole mask; almost every such
        // facet reaches `chars`, which every later view depends on.
        if f & ANY_READ != 0 {
            self.set_fresh(0);
        }
        self.bump_only(f);
    }
    /// [`Self::bump`] with the stale views given (`emit`'s [`STALES`] row).
    #[inline]
    pub(super) fn bump_stale(&mut self, f: FacetSet, stale: u32) {
        self.unfresh(stale);
        self.bump_only(f);
    }
    #[inline]
    pub(super) fn bump_only(&mut self, f: FacetSet) {
        let mut m = f;
        while m != 0 {
            let bit = m.trailing_zeros() as usize;
            if let Some(w) = self.generations.as_chunks_mut::<4>().0.get_mut(bit) {
                *w = u32::from_le_bytes(*w).wrapping_add(1).to_le_bytes();
            }
            m &= m - 1;
        }
    }
}
