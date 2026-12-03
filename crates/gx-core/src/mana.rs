//! `gx-core::mana`: mana pool, payment, restrictions.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A pool is 12 unit cells per seat (gx-state `event::mana`). Payment is an
//! exact matching ([`plan`]): coloured pips take units of their type, `{S}`
//! pips snow units, generic pips any unit with the generic attribute (CR
//! 601.2h, 107.4h, 106.6). A unit of restriction class c pays only when bit
//! c of the cost's admitted mask is set (class 0, unrestricted, always).

use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};

pub mod multi;
pub use multi::{ALTS, MULTI, Multi};

/// A seat's pool cells (zero for a seat past the layout).
pub fn pool<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> [u32; mana::CELLS] {
    let mut out = [0u32; mana::CELLS];
    if let Some(s) = g.regions().seats.get(seat as usize) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = mana::cell(&s.mana_pool, i);
        }
    }
    out
}

/// Whether a mana unit with `key` is admitted by restriction mask `admit`
/// (CR 106.6): class 0 (unrestricted) always is; class `c` (`1..=127`) when
/// bit `c` of `admit` is set.
#[inline]
pub fn admits(admit: u128, key: u16) -> bool {
    let c = mana::class(key);
    c == 0 || (admit != 0 && c < 128 && admit & (1 << c) != 0)
}

/// Demand groups of a payment: one per mana type (coloured and colourless
/// pips), then `{S}`, then generic.
const GROUPS: usize = mana::TYPES + 2;
const G_SNOW: usize = mana::TYPES;
const G_GENERIC: usize = mana::TYPES + 1;
/// No cell (a path's start).
const START: u8 = u8::MAX;

/// Distinct `(key, mask)` flexible buckets one seat's potential holds
/// (05 "Mana potential"): a source with two or more cost-free mana abilities,
/// each adding one unit of the same restriction class and attributes, is one
/// unit that pays as any of their types. Identical `(key, mask)` units share
/// one bucket with a count up to `u8::MAX`. Past this many distinct buckets
/// (or past 255 units in one bucket), a source counts by its first ability
/// and the environment's `mana_approx` counts it.
pub const FLEX: usize = 40;
/// Valid mana-type bits in a flexible unit's mask (one per mana type).
const TYPE_BITS: u8 = (1 << mana::TYPES) - 1;
/// Supply nodes of a matching with flexible buckets: the pool's cells, then
/// the buckets.
const NODES: usize = mana::CELLS + FLEX;

/// A seat's flexible units, grouped into distinct `(key, mask)` buckets (05
/// "Mana potential"): per bucket, its key (the restriction class and
/// attributes; the type nibble is unused), its type mask (bit t: it can be
/// type t), and how many units share that bucket. Fixed arrays, no
/// allocation (D2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flex {
    /// Buckets held.
    pub len: u8,
    /// Each bucket's key.
    pub keys: [u16; FLEX],
    /// Each bucket's type mask (only mana-type bits are kept).
    pub masks: [u8; FLEX],
    /// Units held in each bucket.
    pub counts: [u8; FLEX],
}

impl Flex {
    /// No unit.
    pub const NONE: Self = Self {
        len: 0,
        keys: [0; FLEX],
        masks: [0; FLEX],
        counts: [0; FLEX],
    };

    /// Adds an unmerged unit of `key` (count 1) that can be any mana type in
    /// `mask` (only type bits are kept; a mask with no type bit adds nothing
    /// and returns `true`, CR 106.5). Returns `false`, and adds nothing, when
    /// [`FLEX`] buckets are held. Automatic payment keeps this unmerged form
    /// so each bucket index maps one-to-one to a source.
    pub fn push(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return true;
        }
        let i = usize::from(self.len);
        match (
            self.keys.get_mut(i),
            self.masks.get_mut(i),
            self.counts.get_mut(i),
        ) {
            (Some(k), Some(m), Some(c)) => {
                *k = key | u16::from(mana::NO_TYPE) << 8;
                *m = mask;
                *c = 1;
                self.len += 1;
                true
            }
            _ => false,
        }
    }

    /// Adds one unit of `key` that can be any mana type in `mask`, merging
    /// into an existing bucket with the same stored key (`key | NO_TYPE << 8`)
    /// and masked `mask` (returning `false` at `u8::MAX`), or opening a new
    /// bucket of count 1 via [`push`](Self::push). A mask with no type bit
    /// adds nothing and returns `true` (CR 106.5).
    pub fn push_counted(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return true;
        }
        let stored = key | u16::from(mana::NO_TYPE) << 8;
        let n = usize::from(self.len).min(FLEX);
        for i in 0..n {
            if self.keys.get(i) == Some(&stored) && self.masks.get(i) == Some(&mask) {
                let Some(c) = self.counts.get_mut(i) else {
                    return false;
                };
                let Some(next) = c.checked_add(1) else {
                    return false;
                };
                *c = next;
                return true;
            }
        }
        self.push(key, mask)
    }

    /// Removes one unit from the bucket matching `(key, mask)` (using the same
    /// key and mask normalisation as [`push_counted`](Self::push_counted)),
    /// swap-removing the bucket when its count reaches zero. Returns `false`
    /// when no matching bucket exists.
    pub(crate) fn remove_one(&mut self, key: u16, mask: u8) -> bool {
        let mask = mask & TYPE_BITS;
        if mask == 0 {
            return false;
        }
        let stored = key | u16::from(mana::NO_TYPE) << 8;
        let n = usize::from(self.len).min(FLEX);
        let Some(pos) =
            (0..n).find(|&i| self.keys.get(i) == Some(&stored) && self.masks.get(i) == Some(&mask))
        else {
            return false;
        };
        if let Some(c) = self.counts.get_mut(pos)
            && *c > 1
        {
            *c -= 1;
            return true;
        }
        let last = n - 1;
        if pos != last
            && let (Some(&k), Some(&m), Some(&cnt)) = (
                self.keys.get(last),
                self.masks.get(last),
                self.counts.get(last),
            )
            && let (Some(dk), Some(dm), Some(dc)) = (
                self.keys.get_mut(pos),
                self.masks.get_mut(pos),
                self.counts.get_mut(pos),
            )
        {
            *dk = k;
            *dm = m;
            *dc = cnt;
        }
        self.len = last as u8;
        true
    }
}

/// What a seat could pay with (05 "Mana potential"): the pool's cells with
/// every fixed unit merged in, and the flexible units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    /// Pool cells plus fixed units.
    pub cells: [u32; mana::CELLS],
    /// Flexible units.
    pub flex: Flex,
    /// Multi-unit alternative buckets.
    pub multi: Multi,
}

impl Supply {
    /// The cells alone, no flexible or multi-unit bucket.
    pub const fn of(cells: [u32; mana::CELLS]) -> Self {
        // A literal, not `Flex::NONE` or `Multi::NONE`: zeroed in place,
        // never copied from a constant.
        Self {
            cells,
            flex: Flex {
                len: 0,
                keys: [0; FLEX],
                masks: [0; FLEX],
                counts: [0; FLEX],
            },
            multi: Multi::zeroed(),
        }
    }

    /// Every unit: fixed, flexible, and multi-unit upper bound (`count * max(alt_amt)`).
    pub fn units(&self) -> u32 {
        let fixed: u32 = self.cells.iter().map(|&c| u32::from(mana::count(c))).sum();
        let flex: u32 = self
            .flex
            .counts
            .iter()
            .take(usize::from(self.flex.len))
            .map(|&n| u32::from(n))
            .sum();
        fixed + flex + self.multi.units_upper()
    }
}

/// The type mask of a key: its type's bit (none for no type).
fn type_mask(key: u16) -> u8 {
    1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0)
}

/// Whether a unit of `key` and type mask `mask` can pay a pip of group `g`.
fn accepts(g: usize, key: u16, mask: u8) -> bool {
    match g {
        G_SNOW => mana::attr(key) & mana::SNOW != 0,
        G_GENERIC => mana::attr(key) & mana::GENERIC != 0,
        _ => (mask >> (g & 7)) & 1 != 0,
    }
}

/// A payment being built over `N` supply nodes (the pool's cells, then
/// flexible units): units left per node and units each group takes from
/// each node. Fixed arrays, no allocation (D2).
struct Match<const N: usize> {
    /// Nodes in use.
    len: usize,
    keys: [u16; N],
    masks: [u8; N],
    left: [u16; N],
    take: [[u16; N]; GROUPS],
}

/// A breadth-first search's state over the nodes (one augmenting path).
struct Search<const N: usize> {
    prev: [(u8, u8); N],
    seen: [bool; N],
    queue: [u8; N],
    tail: usize,
}

impl<const N: usize> Search<N> {
    /// Marks node `c`, reached by group `h` from node `p`, and queues it.
    fn visit(&mut self, c: usize, p: u8, h: usize) {
        if let (Some(s), Some(v)) = (self.seen.get_mut(c), self.prev.get_mut(c)) {
            *s = true;
            *v = (p, h as u8);
        }
        if let Some(q) = self.queue.get_mut(self.tail) {
            *q = c as u8;
            self.tail += 1;
        }
    }

    fn seen(&self, c: usize) -> bool {
        self.seen.get(c).copied().unwrap_or(true)
    }
}

impl<const N: usize> Match<N> {
    /// Nothing held, nothing taken: a literal, zeroed in place.
    #[inline]
    fn empty() -> Self {
        Self {
            len: N,
            keys: [0; N],
            masks: [0; N],
            left: [0; N],
            // Built row by row: a nested repeat over the const `N` is
            // zeroed in a temporary and copied.
            take: core::array::from_fn(|_| [0; N]),
        }
    }

    /// Nodes in use: every one for the pool's cells alone (a constant the
    /// loops fold), else the cells and the flexible units held.
    #[inline]
    fn n(&self) -> usize {
        if N == mana::CELLS { N } else { self.len.min(N) }
    }

    /// Node `i` holds `n` units of `key` that can be the types in `mask`,
    /// counted only when `admit` lets them pay.
    fn set(&mut self, i: usize, key: u16, mask: u8, n: u16, admit: u128) {
        if let (Some(k), Some(m), Some(l)) = (
            self.keys.get_mut(i),
            self.masks.get_mut(i),
            self.left.get_mut(i),
        ) {
            *k = key;
            *m = mask;
            *l = if admits(admit, key) { n } else { 0 };
        }
    }

    fn accepts(&self, g: usize, c: usize) -> bool {
        let k = self.key(c);
        // A cell's mask is its type's bit (no store for the pool's cells).
        let m = if c < mana::CELLS {
            type_mask(k)
        } else {
            self.masks.get(c).copied().unwrap_or(0)
        };
        accepts(g, k, m)
    }

    fn key(&self, c: usize) -> u16 {
        self.keys.get(c).copied().unwrap_or(0)
    }

    fn free(&self, c: usize) -> u16 {
        self.left.get(c).copied().unwrap_or(0)
    }

    fn taken(&self, g: usize, c: usize) -> u16 {
        self.take
            .get(g)
            .and_then(|t| t.get(c))
            .copied()
            .unwrap_or(0)
    }

    /// Moves one unit of node `c` into (`up`) or out of group `g`'s take.
    fn give(&mut self, g: usize, c: usize, up: bool) {
        if let Some(t) = self.take.get_mut(g).and_then(|t| t.get_mut(c)) {
            *t = if up { *t + 1 } else { t.saturating_sub(1) };
        }
    }

    /// Whether node `c` holds any admitted unit (free or taken).
    fn holds(&self, c: usize) -> bool {
        self.free(c) > 0 || (0..GROUPS).any(|g| self.taken(g, c) > 0)
    }

    /// A free node group `g` can take, colourless first for generic pips
    /// (a canonical payment keeps coloured mana a later cost may need);
    /// cells come before flexible units, so a flexible unit pays only
    /// what fixed mana cannot.
    fn direct(&self, g: usize) -> Option<usize> {
        let colourless = (mana::TYPES - 1) as u8;
        let free = |c: &usize| self.free(*c) > 0 && self.accepts(g, *c);
        if g == G_GENERIC
            && let Some(c) = (0..self.n())
                .filter(free)
                .find(|&c| mana::ty(self.key(c)) == colourless)
        {
            return Some(c);
        }
        (0..self.n()).find(free)
    }

    /// One more unit for group `g`: a free node, else an augmenting path
    /// that moves other groups' units along to a free node (Hall's
    /// condition holds iff every unit finds one; 05 "Payable").
    fn augment(&mut self, g: usize) -> bool {
        if let Some(c) = self.direct(g) {
            self.take_free(c);
            self.give(g, c, true);
            return true;
        }
        let mut s = Search {
            prev: [(START, 0); N],
            seen: [false; N],
            queue: [0; N],
            tail: 0,
        };
        for c in (0..self.n()).filter(|&c| self.accepts(g, c) && self.holds(c)) {
            s.visit(c, START, g);
        }
        let mut head = 0;
        while let Some(&c) = s.queue.get(head).filter(|_| head < s.tail) {
            head += 1;
            if let Some(end) = self.expand(&mut s, c as usize) {
                self.shift(&s.prev, end);
                return true;
            }
        }
        false
    }

    /// Visits every node a group using node `c` could move to; returns the
    /// first free one.
    fn expand(&self, s: &mut Search<N>, c: usize) -> Option<usize> {
        for h in (0..GROUPS).filter(|&h| self.taken(h, c) > 0) {
            for c2 in 0..self.n() {
                if s.seen(c2) || !self.accepts(h, c2) || !self.holds(c2) {
                    continue;
                }
                s.visit(c2, c as u8, h);
                if self.free(c2) > 0 {
                    return Some(c2);
                }
            }
        }
        None
    }

    fn take_free(&mut self, c: usize) {
        if let Some(l) = self.left.get_mut(c) {
            *l = l.saturating_sub(1);
        }
    }

    /// Applies the path ending at free node `end`.
    fn shift(&mut self, prev: &[(u8, u8); N], end: usize) {
        self.take_free(end);
        let mut cur = end;
        for _ in 0..N {
            let Some(&(p, h)) = prev.get(cur) else {
                return;
            };
            self.give(h as usize, cur, true);
            if p == START {
                return;
            }
            self.give(h as usize, p as usize, false);
            cur = p as usize;
        }
    }

    /// Matches every pip of `pips` in group order; false at the first
    /// that finds no unit (the matching is maximum, so none can).
    #[inline]
    fn fill(&mut self, pips: &Pips) -> bool {
        for g in 0..GROUPS {
            for _ in 0..pips.get(pip_of(g)).copied().unwrap_or(0) {
                if !self.augment(g) {
                    return false;
                }
            }
        }
        true
    }

    /// Units spent from each of the first [`mana::CELLS`] nodes.
    #[inline]
    fn spent(&self) -> [u16; mana::CELLS] {
        let mut out = [0u16; mana::CELLS];
        for t in &self.take {
            for (o, x) in out.iter_mut().zip(t) {
                *o += x;
            }
        }
        out
    }
}

/// The pip index of demand group `g` (coloured and colourless types, then
/// `{S}`, then generic).
const fn pip_of(g: usize) -> usize {
    match g {
        G_SNOW => SNOW,
        G_GENERIC => GENERIC,
        _ => g,
    }
}

impl Match<{ mana::CELLS }> {
    /// The pool `cells` with only the units `admit` lets pay, nothing taken.
    #[inline]
    fn of(cells: &[u32; mana::CELLS], admit: u128) -> Self {
        let mut m = Self::empty();
        // No restricted unit in play (the common case, `admit` 0): the
        // admitted units are the unrestricted ones, one test each.
        if admit == 0 {
            for ((k, l), c) in m.keys.iter_mut().zip(m.left.iter_mut()).zip(cells) {
                *k = mana::key_of(*c);
                if mana::class(*k) == 0 {
                    *l = mana::count(*c);
                }
            }
            return m;
        }
        for ((k, l), c) in m.keys.iter_mut().zip(m.left.iter_mut()).zip(cells) {
            *k = mana::key_of(*c);
            if admits(admit, *k) {
                *l = mana::count(*c);
            }
        }
        m
    }
}

impl Match<NODES> {
    /// A supply's cells, then its flexible buckets with each bucket's unit
    /// count as capacity (0 when its masked type bits are empty).
    #[inline]
    fn of_supply(s: &Supply, admit: u128) -> Self {
        let mut m = Self::empty();
        for (i, &c) in s.cells.iter().enumerate() {
            let k = mana::key_of(c);
            m.set(i, k, type_mask(k), mana::count(c), admit);
        }
        let n = usize::from(s.flex.len).min(FLEX);
        for (i, ((&k, &mask), &count)) in s
            .flex
            .keys
            .iter()
            .zip(&s.flex.masks)
            .zip(&s.flex.counts)
            .take(n)
            .enumerate()
        {
            let mask = mask & TYPE_BITS;
            let cap = if mask != 0 { u16::from(count) } else { 0 };
            m.set(mana::CELLS + i, k, mask, cap, admit);
        }
        m.len = mana::CELLS + n;
        m
    }
}

/// What `pips` still owes after the pool `cells` pays all it can: per pip,
/// the units no payment from the pool covers (the CR 601.2g window's
/// readout; zero everywhere iff [`plan`] pays). The same matching as
/// [`plan`], which is maximum (a pip that finds no augmenting path finds
/// none later), so the total owed is the least any payment leaves; coloured
/// pips are matched first, so what stays owed leans generic. Read only; a
/// session calls it once per mana window it writes, never per event.
pub fn owed(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> Pips {
    let mut m = Match::of(cells, admit);
    let mut out = [0u8; 8];
    for g in 0..GROUPS {
        let i = pip_of(g);
        for _ in 0..pips.get(i).copied().unwrap_or(0) {
            if !m.augment(g)
                && let Some(o) = out.get_mut(i)
            {
                *o = o.saturating_add(1);
            }
        }
    }
    out
}

/// Units to spend from each cell to pay `pips`, or None when the pool
/// cannot pay them (CR 601.2g, 601.2h, 107.4h). Exact: coloured pips take
/// units of their type, `{S}` pips snow units, generic pips generic-able
/// units, matched by augmenting paths, so no cell order makes a payable
/// cost look unpayable (REVIEW-main-1b83484 F12).
pub fn plan(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> Option<[u16; mana::CELLS]> {
    // Nothing to pay (most mana abilities' costs, which every listing
    // checks): no matching to build.
    if *pips == [0; 8] {
        return Some([0; mana::CELLS]);
    }
    // Specialise the common unrestricted case (`admit == 0`) so LLVM folds
    // the constant mask and packs the 12 cell-key loads/stores instead of
    // spilling them one by one (#791).
    if admit == 0 {
        plan_with(cells, pips, 0)
    } else {
        plan_with(cells, pips, admit)
    }
}

#[inline(always)]
fn plan_with(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> Option<[u16; mana::CELLS]> {
    let mut m = Match::of(cells, admit);
    m.fill(pips).then(|| m.spent())
}

/// [`plan`] over a supply with flexible buckets (CR 601.2g, 601.2h, 106.1):
/// the same matching, where each flexible bucket has capacity `counts[i]` and
/// each of its units pays one pip of any group its mask admits or one generic
/// pip. Returns the units spent per cell and, per bucket, the assigned type
/// ([`mana::NO_TYPE`] when nothing is taken from that bucket; for a count-1
/// bucket, the type it was assigned, with its lowest type for a generic or
/// `{S}` pip; for a counted bucket, the lowest type assigned to any of its
/// units). Only automatic payment reads the returned type array, and automatic
/// payment never builds counted buckets (it adds each source with
/// [`Flex::push`]). Cells are tried first, so flexible units pay only what
/// fixed mana does not. Cost: one supply node per distinct bucket; with none
/// it is [`plan`]. Ignores `s.multi` (autopay pays by real activations and
/// never builds a `Multi`; callers must pass `s.multi.len == 0`).
pub fn plan_flex(s: &Supply, pips: &Pips, admit: u128) -> Option<([u16; mana::CELLS], [u8; FLEX])> {
    debug_assert!(s.multi.len == 0);
    let mut m = Match::of_supply(s, admit);
    if !m.fill(pips) {
        return None;
    }
    let mut ty = [mana::NO_TYPE; FLEX];
    for (i, t) in ty.iter_mut().enumerate().take(usize::from(s.flex.len)) {
        let c = mana::CELLS + i;
        let mask = m.masks.get(c).copied().unwrap_or(0);
        if let Some(t_min) = (0..GROUPS)
            .filter(|&g| m.taken(g, c) > 0)
            .map(|g| {
                if g < mana::TYPES {
                    g as u8
                } else {
                    mask.trailing_zeros() as u8
                }
            })
            .min()
        {
            *t = t_min;
        }
    }
    Some((m.spent(), ty))
}

/// Fast exact payability over fixed cells when there are no `{S}` pips: each
/// unit pays at most one typed pip and (if `GENERIC`) generic pips, so spending
/// non-generic units on typed pips first is necessary and sufficient.
pub(crate) fn pays_cells(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> bool {
    if *pips == [0; 8] {
        return true;
    }
    if pips.get(SNOW).copied().unwrap_or(0) != 0 {
        return plan(cells, pips, admit).is_some();
    }
    let mut by_type = [0u32; mana::TYPES];
    let mut non_gen = [0u32; mana::TYPES];
    let mut gen_total = 0u32;
    for &c in cells {
        let n = u32::from(mana::count(c));
        if n == 0 {
            continue;
        }
        let k = mana::key_of(c);
        if !admits(admit, k) {
            continue;
        }
        let t = usize::from(mana::ty(k));
        let is_gen = mana::attr(k) & mana::GENERIC != 0;
        if let (Some(bt), Some(ng)) = (by_type.get_mut(t), non_gen.get_mut(t)) {
            *bt += n;
            if !is_gen {
                *ng += n;
            }
        }
        if is_gen {
            gen_total += n;
        }
    }
    let mut need_gen = u32::from(pips.get(GENERIC).copied().unwrap_or(0));
    for ((&p, &bt), &ng) in pips.iter().zip(&by_type).zip(&non_gen) {
        let p = u32::from(p);
        if bt < p {
            return false;
        }
        need_gen += p.saturating_sub(ng);
    }
    gen_total >= need_gen
}

/// Whether `s` pays `pips` (CR 601.2g): direct count check on cells with no
/// flexible or snow pips, else the full matching.
#[inline]
pub fn pays(s: &Supply, pips: &Pips, admit: u128) -> bool {
    if s.multi.len != 0 {
        multi::pays_multi(s, pips, admit)
    } else if s.flex.len == 0 {
        pays_cells(&s.cells, pips, admit)
    } else if *pips == [0; 8] {
        true
    } else {
        Match::of_supply(s, admit).fill(pips)
    }
}

/// Adds `n` units of `key` to `seat`'s pool (CR 106.4): one `AddMana`.
pub fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    key: u16,
    n: u8,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::AddMana, b)
        .with_seat(seat)
        .with_c(mana::word(key, n));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Pays `pips` from `seat`'s pool: one `SpendMana` per cell used, in one
/// batch (CR 601.2h); a cost that spends nothing writes nothing and takes
/// no batch id. `Ok(false)` and nothing written when it cannot pay.
pub fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    let cells = pool(cx.g, seat);
    let Some(take) = plan(&cells, pips, admit) else {
        return Ok(false);
    };
    // A cost with no pip spends nothing: no row, so no batch id (an id no
    // row names would leave replay behind the live game, #486).
    if take.iter().all(|&t| t == 0) {
        return Ok(true);
    }
    let b = cx.batch()?;
    for (c, &t) in cells.iter().zip(&take) {
        let mut t = t;
        while t > 0 {
            let n = t.min(255);
            let ev = Event::new(K::SpendMana, b)
                .with_seat(seat)
                .with_c(mana::word(mana::key_of(*c), n as u8));
            cx.emit_with(&ev, &[])?;
            t -= n;
        }
    }
    Ok(true)
}

/// Adds mana word `w` to a copy of a pool's cells (the `AddMana` fold's
/// rule: the cell of its key, else the first empty cell; a 13th key or a
/// word of no type is dropped, as a listing must not stall).
pub fn merge(cells: &mut [u32; mana::CELLS], w: u32) {
    let key = mana::key_of(w);
    let n = (w >> 16) & 0xff;
    if n == 0 || mana::ty(key) == mana::NO_TYPE {
        return;
    }
    let at = cells
        .iter()
        .position(|&c| mana::count(c) > 0 && mana::key_of(c) == key)
        .or_else(|| cells.iter().position(|&c| mana::count(c) == 0));
    if let Some(c) = at.and_then(|i| cells.get_mut(i)) {
        let total = u32::from(mana::count(*c)).saturating_add(n).min(0xffff);
        *c = u32::from(key) | total << 16;
    }
}
