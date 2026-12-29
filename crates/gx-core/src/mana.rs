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
use crate::cost::PipCost;

pub(crate) mod any;
pub mod coupled;
pub mod multi;
pub use coupled::{COUPLED, COUPLED_WORDS, Coupled};
pub use multi::{ALTS, MULTI, Multi};
pub mod rider;
pub mod typed;
pub(crate) use spent::spend;
pub(crate) mod spent;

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

/// Snow supertype bit in a `chars` entry's supertype byte (CR 205.4g;
/// `docs/hld/layouts/02-signature.toml`).
pub(crate) const SUP_SNOW: u8 = 1 << 3;

/// `mana::SNOW` positioned in the attribute nibble (bits 12..16) of a unit
/// key or mana word (CR 107.4h, 205.4g).
pub(crate) const SNOW_BIT: u16 = (mana::SNOW as u16) << 12;

/// Whether `e` carries the Snow supertype in layered `chars` (CR 205.4g).
#[inline]
pub(crate) fn entry_is_snow(e: &gx_state::store::d06_layers::ChEntry) -> bool {
    !gx_state::mutant::on("snow-mana-untagged") && gx_view::sba_cand::supertypes(e) & SUP_SNOW != 0
}

/// Whether the object in `slot` carries the Snow supertype in `d`'s `chars`
/// view (CR 205.4g). Callers pull `ViewId::Chars` first.
#[inline]
pub(crate) fn slot_is_snow<D: gx_view::derive::Buffer + ?Sized>(d: &D, slot: u16) -> bool {
    gx_view::chars::get(&d.view(), usize::from(slot)).is_some_and(|e| entry_is_snow(&e))
}

/// ORs [`mana::SNOW`] into mana word `w`'s attribute nibble when `snow` is true
/// (CR 107.4h, 205.4g).
#[inline]
pub(crate) const fn with_snow(w: u32, snow: bool) -> u32 {
    if snow { w | SNOW_BIT as u32 } else { w }
}

/// Whether a mana unit with `key` is admitted by restriction mask `admit`
/// (CR 106.6): class 0 (unrestricted) and rider classes (`>= 128`) always are;
/// class `c` (`1..=127`) when bit `c` of `admit` is set.
#[inline]
pub fn admits(admit: u128, key: u16) -> bool {
    let c = typed::kind(key);
    if c == 0 || rider::is_rider(c) {
        return true;
    }
    // A class byte that is a creature type's rank (CR 106.6, 205.3m): the one
    // gate of such mana, off the common path.
    if mana::of_type(mana::attr(key)) {
        return typed::admits(admit, key);
    }
    admit != 0 && admit & (1 << c) != 0
}

/// Demand groups of a payment: one per mana type (coloured and colourless
/// pips), then `{S}`, then generic.
const GROUPS: usize = mana::TYPES + 2;
const G_SNOW: usize = mana::TYPES;
const G_GENERIC: usize = mana::TYPES + 1;
/// No cell (a path's start).
const START: u8 = u8::MAX;

mod flex;
use flex::TYPE_BITS;
pub use flex::{FLEX, Flex};
/// Supply nodes of a matching with flexible buckets: the pool's cells, then
/// the buckets.
const NODES: usize = mana::CELLS + FLEX;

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
    /// Mana abilities whose cost includes mana (CR 605.1a, 601.2g).
    pub coupled: Coupled,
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
            coupled: Coupled::zeroed(),
        }
    }

    /// Every unit: fixed, flexible, and multi-unit upper bound (`count * max(alt_amt)`),
    /// and what the coupled sources add past their costs.
    pub fn units(&self) -> u32 {
        let fixed: u32 = self.cells.iter().map(|&c| u32::from(mana::count(c))).sum();
        let flex: u32 = self
            .flex
            .counts
            .iter()
            .take(usize::from(self.flex.len))
            .map(|&n| u32::from(n))
            .sum();
        let coupled = if self.coupled.len == 0 {
            0
        } else {
            self.coupled.units_upper()
        };
        fixed + flex + self.multi.units_upper() + coupled
    }
}

/// The type mask of a key: its type's bit (none for no type).
pub(crate) fn type_mask(key: u16) -> u8 {
    1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0)
}

/// Whether a unit of `key` and type mask `mask` can pay a pip of group `g`.
pub(crate) fn accepts(g: usize, key: u16, mask: u8) -> bool {
    match g {
        G_SNOW => gx_state::mutant::on("any-mana-pays-snow") || mana::attr(key) & mana::SNOW != 0,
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
    /// Some admitted node holds a unit under a non-zero restriction class.
    restricted: bool,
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
            restricted: false,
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
    /// (a canonical payment keeps coloured mana a later cost may need), then
    /// a unit admitted under a restriction class before an unrestricted one
    /// of the same type (the restricted unit can pay fewer later costs, so
    /// keeping the unrestricted one serves the same principle, CR 106.6);
    /// lowest index within each group, and cells come before flexible units,
    /// so a flexible unit pays only what fixed mana cannot.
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
        // Folded away when no admitted unit carries a restriction class (`admit == 0`).
        if self.restricted
            && let Some(c) = (0..self.n()).filter(free).find(|&c| {
                let cl = typed::kind(self.key(c));
                cl != 0 && !rider::is_rider(cl)
            })
        {
            return Some(c);
        }
        // A persisting unit goes last (CR 601.2h): spending it first only empties more mana.
        // One that stays until end of turn goes after one that stays until end of combat.
        let first = gx_state::mutant::on("mana-persist-spent-first");
        let combat = 1 + 2 * u8::from(gx_state::mutant::on("mana-combat-persist-spent-last"));
        let key = |c: usize| {
            let k = match typed::kind(self.key(c)) {
                cl if rider::persists_turn(cl) => 2u8,
                cl if rider::persists_combat(cl) => combat,
                _ => 0,
            };
            if first { 3 - k } else { k }
        };
        (0..self.n()).filter(free).min_by_key(|&c| key(c))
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
        self.augment_path(g)
    }

    fn augment_path(&mut self, g: usize) -> bool {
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
        // admitted units are unrestricted and rider ones.
        if admit == 0 {
            for ((k, l), c) in m.keys.iter_mut().zip(m.left.iter_mut()).zip(cells) {
                *k = mana::key_of(*c);
                let cl = typed::kind(*k);
                if cl == 0 || rider::is_rider(cl) {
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
        m.restricted = true;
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
        // A non-zero `admit` is the only way a unit with a class gets a
        // non-zero `left`; the flag is a hint for `direct`'s order.
        m.restricted = admit != 0;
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
    if any::any(admit) {
        return any::owed(cells, pips, admit);
    }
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
/// cost look unpayable.
#[inline(always)]
pub fn plan(c: &[u32; mana::CELLS], p: &impl PipCost, a: u128) -> Option<[u16; mana::CELLS]> {
    p.as_pips()
        .map_or_else(|| flex::plan_wide(c, p, a), |q| plan_pips(c, &q, a))
}

fn plan_pips(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> Option<[u16; mana::CELLS]> {
    // Nothing to pay (most mana abilities' costs, which every listing
    // checks): no matching to build.
    if *pips == [0; 8] {
        return Some([0; mana::CELLS]);
    }
    // An empty pool pays no non-zero cost: every pip is a count of units to
    // match (W U B R G C, {S}, generic; `gx_prog::spell::Pips`), and with no
    // unit in any cell the first augmenting step finds no path. Returns the
    // same `None` without building the matching (IL2).
    if cells.iter().all(|&c| mana::count(c) == 0) {
        return None;
    }
    // Specialise the common unrestricted case (`admit == 0`) so LLVM folds
    // the constant mask and packs the 12 cell-key loads/stores instead of
    // spilling them one by one (#791).
    if admit == 0 {
        plan_with(cells, pips, 0)
    } else if any::any(admit) {
        flex::plan_wide(cells, pips, admit)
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
pub fn plan_flex<P: PipCost>(
    s: &Supply,
    p: &P,
    a: u128,
) -> Option<([u16; mana::CELLS], [u8; FLEX])> {
    debug_assert!(s.multi.len == 0);
    if any::any(a) {
        // No tap pays here (autopay), so the buckets stay as they are.
        let (t, a) = any::plain(p, a);
        return plan_flex(s, &t, a);
    }
    let mut m = Match::of_supply(s, a);
    if !m.fill_cost(p) {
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
#[inline(always)]
pub(crate) fn pays_cells(c: &[u32; mana::CELLS], p: &impl PipCost, a: u128) -> bool {
    p.as_pips().map_or_else(
        || flex::plan_wide(c, p, a).is_some(),
        |q| pays_cells_pips(c, &q, a),
    )
}

fn pays_cells_pips(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> bool {
    if *pips == [0; 8] {
        return true;
    }
    if pips.get(SNOW).copied().unwrap_or(0) != 0 {
        return plan(cells, pips, admit).is_some();
    }
    if !gx_state::mutant::LIVE {
        let any = cells.iter().fold(0u32, |a, &c| a | c);
        if any >> 16 == 0 {
            return false;
        }
        if admit == 0 {
            return pays_cells_unrestricted(cells, pips);
        }
    }
    pays_cells_general(cells, pips, admit)
}

/// Fast unrestricted (`admit == 0`, release) payability check over fixed cells:
/// avoids zeroing and updating `non_gen` when every cell pays generic (the
/// common case) and checks total mana before individual coloured pips.
#[inline(always)]
fn pays_cells_unrestricted(cells: &[u32; mana::CELLS], pips: &Pips) -> bool {
    const PLAIN_MASK: u16 = 0x00FF | ((mana::GENERIC as u16) << 12);
    const PLAIN_WANT: u16 = (mana::GENERIC as u16) << 12;
    let mut by_type = [0u32; mana::TYPES];
    let mut gen_total = 0u32;
    let mut has_non_gen = false;
    for &c in cells {
        let n = u32::from(mana::count(c));
        if n == 0 {
            continue;
        }
        let k = mana::key_of(c);
        if k & PLAIN_MASK == PLAIN_WANT {
            let t = usize::from(mana::ty(k));
            if let Some(bt) = by_type.get_mut(t) {
                *bt += n;
            }
            gen_total += n;
        } else {
            let class = typed::kind(k);
            if class != 0 && !rider::is_rider(class) {
                continue;
            }
            let is_gen = mana::attr(k) & mana::GENERIC != 0;
            if !is_gen {
                has_non_gen = true;
                break;
            }
            let t = usize::from(mana::ty(k));
            if let Some(bt) = by_type.get_mut(t) {
                *bt += n;
            }
            gen_total += n;
        }
    }
    if has_non_gen {
        return pays_cells_general(cells, pips, 0);
    }
    let mut need_total = u32::from(pips.get(GENERIC).copied().unwrap_or(0));
    for (&p, &bt) in pips.iter().zip(&by_type) {
        let p = u32::from(p);
        if bt < p {
            return false;
        }
        need_total += p;
    }
    gen_total >= need_total
}

fn pays_cells_general(cells: &[u32; mana::CELLS], pips: &Pips, admit: u128) -> bool {
    if any::any(admit) {
        return flex::plan_wide(cells, pips, admit).is_some();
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
        let is_gen = mana::attr(k) & mana::GENERIC != 0 && spent::colour_pays_generic(t);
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
    for (i, ((&p, &bt), &ng)) in pips.iter().zip(&by_type).zip(&non_gen).enumerate() {
        let (p, bt) = (u32::from(p), spent::colourless_from_any(i, bt, &by_type));
        if bt < p && !gx_state::mutant::on("typed-pip-paid-by-any-mana") {
            return false;
        }
        need_gen += p.saturating_sub(ng);
    }
    gen_total >= need_gen || spent::generic_waived()
}

/// Whether `s` pays `pips` (CR 601.2g): direct count check on cells with no
/// flexible or snow pips, else the full matching; failing that, with its
/// coupled sources activated ([`coupled`], CR 605.3a).
#[inline]
pub fn pays(s: &Supply, pips: &impl PipCost, admit: u128) -> bool {
    pays_base(s, pips, admit) || (s.coupled.len != 0 && coupled::pays(s, &pips.wide(), admit))
}

/// What a test says of a payment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Told {
    /// It is paid.
    Pays,
    /// Surely not, whatever is activated in whatever order ([`lacks`]).
    Lacks,
    /// No way was found, which is no proof.
    Open,
}

/// [`pays`], with a no told apart as [`lacks`] does, in the steps that `pays` takes.
#[inline]
pub(crate) fn told(s: &Supply, pips: &impl PipCost, admit: u128) -> Told {
    if pays_base(s, pips, admit) {
        return Told::Pays;
    }
    if s.coupled.len == 0 {
        return Told::Lacks;
    }
    match coupled::told(s, &pips.wide(), admit) {
        Told::Open if search_is_proof() => Told::Lacks,
        said => said,
    }
}

/// Engine point (wrong): what the search of coupled sources does not find is not there.
#[inline(always)]
fn search_is_proof() -> bool {
    gx_state::mutant::on("coupled-search-no-is-sure")
}

/// Whether `s` surely does not pay `pips`, whatever is activated in whatever order (CR 601.2g,
/// 605.3a). A [`pays`] that says no is no proof of it with coupled sources: its search lets them pay
/// for each other only so far, and has an end ([`coupled::refuted`] has neither).
pub(crate) fn lacks(s: &Supply, pips: &impl PipCost, admit: u128) -> bool {
    if search_is_proof() {
        return !pays(s, pips, admit);
    }
    // Most costs are paid without a coupled source, which is far cheaper to see than a proof.
    !pays_base(s, pips, admit) && (s.coupled.len == 0 || coupled::refuted(s, &pips.wide(), admit))
}

/// [`pays`] leaving the coupled sources out.
#[inline]
fn pays_base(s: &Supply, pips: &impl PipCost, admit: u128) -> bool {
    if s.multi.len != 0 {
        multi::pays_multi(s, pips, admit)
    } else if s.flex.len == 0 {
        pays_cells(&s.cells, pips, admit)
    } else if pips.as_pips() == Some([0; 8]) {
        true
    } else if any::any(admit) {
        let (s, t, admit) = any::eased(s, pips, admit);
        Match::of_supply(&s, admit).fill_cost(&t)
    } else {
        Match::of_supply(s, admit).fill_cost(pips)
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

/// A mana word with its type resolved for the source that adds it (CR 106.1,
/// 607.2): a word whose type nibble is [`mana::CHOSEN`] takes the colour index
/// `chosen` the source chose, and is no word at all (`None`) when the source
/// chose none, so the ability adds nothing (CR 106.5). Any other word is
/// returned as it is, so a source with no such word pays nothing new.
pub fn resolved(w: u32, chosen: Option<u8>) -> Option<u32> {
    let key = mana::key_of(w);
    if mana::ty(key) != mana::CHOSEN {
        return Some(w);
    }
    let ty = chosen.filter(|&c| usize::from(c) < mana::TYPES)?;
    let k = mana::key(mana::class(key), ty, mana::attr(key));
    Some(mana::word(k, ((w >> 16) & 0xff) as u8))
}

/// [`resolved`], then the type rank `rank` of a word limited to creature spells
/// of the chosen type ([`typed::resolved`], CR 607.2d); a word with neither
/// placeholder is returned as it is.
pub fn resolved_for(w: u32, chosen: Option<u8>, rank: u8) -> Option<u32> {
    typed::resolved(resolved(w, chosen)?, rank)
}

/// Pays `pips` from `seat`'s pool: one `SpendMana` per cell used, in one
/// batch (CR 601.2h). `Ok(false)` and nothing written when it cannot pay.
pub fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    Ok(pay_cells(cx, seat, pips, admit)?.is_some())
}

/// Pre-payment pool cells and the units spent from each cell.
pub(crate) type Paid = ([u32; mana::CELLS], [u16; mana::CELLS]);

/// Pays `pips` from `seat`'s pool as [`pay`] does, returning the pre-payment
/// pool cells and units spent per cell (or `None` when it cannot pay).
pub(crate) fn pay_cells<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &impl PipCost,
    admit: u128,
) -> Result<Option<Paid>, StepError> {
    let cells = pool(cx.g, seat);
    match plan(&cells, pips, admit) {
        Some(take) => spend(cx, seat, (cells, spent::whole_cells(take, &cells))).map(Some),
        None => Ok(None),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pays_cells_unrestricted_matches_general() {
        let cases: [([u32; mana::CELLS], Pips); 5] = [
            ([0; mana::CELLS], [1, 0, 0, 0, 0, 0, 0, 0]),
            (
                [
                    mana::word(mana::key(0, 0, mana::GENERIC), 2),
                    mana::word(mana::key(0, 1, mana::GENERIC), 1),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                [1, 1, 0, 0, 0, 0, 0, 1],
            ),
            (
                [
                    mana::word(mana::key(1, 0, mana::GENERIC), 5),
                    mana::word(mana::key(128, 2, mana::GENERIC), 1),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                [0, 0, 1, 0, 0, 0, 0, 0],
            ),
            (
                [
                    mana::word(mana::key(0, 3, 0), 2),
                    mana::word(mana::key(0, 4, mana::GENERIC), 1),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                [0, 0, 0, 1, 0, 0, 0, 2],
            ),
            (
                [
                    mana::word(mana::key(0, 3, 0), 2),
                    mana::word(mana::key(0, 4, mana::GENERIC), 2),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                [0, 0, 0, 2, 0, 0, 0, 2],
            ),
        ];
        for (cells, pips) in cases {
            assert_eq!(
                pays_cells_unrestricted(&cells, &pips),
                pays_cells_general(&cells, &pips, 0)
            );
        }
    }
}
