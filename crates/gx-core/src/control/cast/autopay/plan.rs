//! `gx-core::control::cast::autopay::plan`: canonical payment planner
//! (CR 601.2g, 601.2h, 605.3a; D-XPAR1).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! Pure, allocation-free subset search over up to [`MAX_CANDS`] untapped
//! mechanical mana sources, bounded by [`MAX_NODES`] search nodes and
//! recursion depth at most [`MAX_CANDS`].
//!
//! Among all subsets whose mana, together with the pool, pays the locked cost,
//! chooses the subset smallest by, in order:
//!
//! 1. fewest creature sources;
//! 2. fewest sources in total;
//! 3. the ascending list of their keys, compared element by element, lowest
//!    first.
//!
//! [`each_minimal`] walks the same targets and records every paying subset no
//! kept subset contains, which is the set of distinct plans (by what they
//! leave untapped) a payment search would choose among; it writes no store and
//! changes nothing [`best`] does.
//!
//! Interchangeable candidates (the same creature flag and mana) are walked as
//! classes, a count per class lowest keys first, which finds the same set in
//! fewer nodes (rule 3 always prefers a class's lowest keys).
//!
//! Keys are supplied by the caller (permanent slots in the engine; object refs
//! in parity drivers). When the candidate cap or node budget is exceeded (or
//! the cost cannot be paid), [`best`] returns `None` so the caller keeps its
//! fallback.

use gx_prog::spell::Pips;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::{Ctx, GameStore, Mech, act_, mech_with};
use crate::mana::{self, Supply};

mod search;
pub(super) mod sparing;
#[cfg(test)]
mod tests;
use search::{Acc, Search};

/// Maximum candidates accepted by [`best`] (recursion depth is bounded by this).
pub const MAX_CANDS: usize = 24;
/// Maximum search nodes explored by [`best`] before returning `None`.
pub const MAX_NODES: u32 = 4096;
/// Maximum distinct minimal paying subsets [`each_minimal`] records.
pub const MAX_PLANS: usize = 32;
/// Maximum distinct constant `ADD_MANA` words recorded per fixed ability.
pub const MAX_WORDS: usize = unit::TYPES;

/// Bitmask of valid mana types (`W, U, B, R, G, C`).
const TYPE_BITS: u8 = (1 << unit::TYPES) - 1;

/// What one candidate source adds when tapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Yield {
    /// Fixed mana words added together by activating ability `abil` (unused
    /// entries are 0).
    Fixed {
        words: [u32; MAX_WORDS],
        len: u8,
        abil: u8,
    },
    /// One flexible unit of restriction class and attributes `rest`
    /// (`key & 0xf0ff`) choosing any mana type whose bit is set in `mask`,
    /// via ability `abil[t]`.
    Flex {
        rest: u16,
        mask: u8,
        abil: [u8; unit::TYPES],
    },
}

/// One candidate untapped mechanical mana source for [`best`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cand {
    /// Caller-supplied sort key (slot in the engine; object ref in a driver).
    pub key: u32,
    /// Whether this source is a creature (rule key 1).
    pub creature: bool,
    /// Mana yield of this source's mechanical abilities.
    pub yield_: Yield,
}

impl Cand {
    /// Empty placeholder for stack-allocated candidate arrays.
    pub const EMPTY: Self = Self {
        key: 0,
        creature: false,
        yield_: Yield::Fixed {
            words: [0; MAX_WORDS],
            len: 0,
            abil: 0,
        },
    };

    /// A candidate adding one unrestricted, generic-capable unit of type `ty`.
    pub const fn one(key: u32, creature: bool, ty: u8) -> Self {
        let mut words = [0u32; MAX_WORDS];
        words[0] = unit::word(unit::key(0, ty, unit::GENERIC), 1);
        Self {
            key,
            creature,
            yield_: Yield::Fixed {
                words,
                len: 1,
                abil: 0,
            },
        }
    }

    /// A candidate adding the constant mana words in `words` via ability
    /// `abil`. Returns `None` if more than [`MAX_WORDS`] distinct words are
    /// needed.
    pub fn fixed(key: u32, creature: bool, words: &[u32], abil: u8) -> Option<Self> {
        let (mut buf, mut len) = ([0u32; MAX_WORDS], 0u8);
        for &w in words {
            push_word(&mut buf, &mut len, w)?;
        }
        let yield_ = Yield::Fixed {
            words: buf,
            len,
            abil,
        };
        Some(Self {
            key,
            creature,
            yield_,
        })
    }

    /// A flexible one-unit candidate choosing any type in `mask`.
    pub const fn flex(
        key: u32,
        creature: bool,
        rest: u16,
        mask: u8,
        abil: [u8; unit::TYPES],
    ) -> Self {
        let yield_ = Yield::Flex {
            rest,
            mask: mask & TYPE_BITS,
            abil,
        };
        Self {
            key,
            creature,
            yield_,
        }
    }

    /// The ability index to activate for this candidate, given the type
    /// assigned to a flexible source by [`assign`].
    pub fn ability_for(&self, assigned_ty: u8) -> Option<u8> {
        match self.yield_ {
            Yield::Fixed { abil, .. } => Some(abil),
            Yield::Flex { abil, .. } => abil
                .get(usize::from(assigned_ty))
                .copied()
                .filter(|&a| a != u8::MAX),
        }
    }
}

/// Records constant mana word `w` into `words[..*len]`, merging identical
/// keys when their sum fits in one byte (as `mana::merge` reads bits 16..24).
fn push_word(words: &mut [u32; MAX_WORDS], len: &mut u8, w: u32) -> Option<()> {
    let key = unit::key_of(w);
    let add = (w >> 16) & 0xff;
    if add == 0 || usize::from(unit::ty(key)) >= unit::TYPES {
        return Some(());
    }
    let cur_len = usize::from(*len);
    for slot in words.iter_mut().take(cur_len) {
        if unit::key_of(*slot) == key {
            let cur = (*slot >> 16) & 0xff;
            if cur + add <= 0xff {
                *slot = u32::from(key) | ((cur + add) << 16);
                return Some(());
            }
        }
    }
    *words.get_mut(cur_len)? = u32::from(key) | (add << 16);
    *len += 1;
    Some(())
}

/// Extracts the fixed yield of `slot`'s ability `abil`.
fn fixed_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    abil: u8,
) -> Option<Yield> {
    let ab = act_::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, abil)?;
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let mut words = [0u32; MAX_WORDS];
    let mut len = 0u8;
    for (pc, &op) in ab.effect.ops.iter().enumerate() {
        // An amount counted from the board adds what it counts now (CR 106.4,
        // 605.3b), as the mana potential reads it; a count of none adds none
        // (CR 106.5).
        let w = act_::yield_of(op, ab.effect.consts).or_else(|| {
            act_::counted_yield(cx, ab.effect.ops, ab.effect.consts, seat, Some(slot), pc)
        });
        if let Some(w) = w {
            push_word(&mut words, &mut len, mana::with_snow(w, snow))?;
        }
    }
    Some(Yield::Fixed { words, len, abil })
}

/// Collects `seat`'s ready mechanical mana sources (excluding `reserved`)
/// into `out`, using each permanent's slot as its `key`.
///
/// Returns `None` if there are more than [`MAX_CANDS`] ready mechanical
/// sources, or if a source has non-uniform multi-ability yields that cannot
/// be represented as one fixed or flexible candidate.
pub fn collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    reserved: Option<u16>,
    out: &mut [Cand; MAX_CANDS],
) -> Option<usize> {
    collect_admit(cx, seat, reserved, 0, out)
}

/// Like [`collect`], keeping only mechanical abilities whose mana words are
/// admitted by `admit` (CR 106.6).
pub fn collect_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    reserved: Option<u16>,
    admit: u128,
    out: &mut [Cand; MAX_CANDS],
) -> Option<usize> {
    collect_steady(cx, seat, reserved, admit, out).map(|(n, _)| n)
}

/// [`collect_admit`], and whether no source's answer may change with another
/// permanent's tap (`Mech::steady`), ready or not.
pub(super) fn collect_steady<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    reserved: Option<u16>,
    admit: u128,
    out: &mut [Cand; MAX_CANDS],
) -> Option<(usize, bool)> {
    let mine = act_::controlled(cx, seat, true);
    let _ = cx.pull(ViewId::Chars);
    let (mut n, mut steady) = (0usize, true);
    let mut memo = MechMemo::new();
    for slot in act_::bits(&mine) {
        if reserved == Some(slot) {
            continue;
        }
        let m = mech_with(cx, seat, slot, admit, &mut memo);
        steady &= m.steady;
        let Some(first) = m.first else {
            continue;
        };
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let nb = m.buckets(&mut bk);
        let yield_ = if nb >= 2 {
            // Two restriction classes: one candidate carries one key, so the
            // flexible step's per-key units model this source and the bounded
            // search stands down (05 "Mana potential", CR 106.6).
            return None;
        } else if nb == 1 {
            Yield::Flex {
                rest: bk[0].0,
                mask: bk[0].1 & TYPE_BITS,
                abil: m.abil,
            }
        } else if m.units && m.mask.count_ones() == 1 {
            let mut words = [0u32; MAX_WORDS];
            let t = usize::from(m.mask.trailing_zeros() as u8);
            words[0] = unit::word(m.keys.get(t).copied().unwrap_or(0), 1);
            Yield::Fixed {
                words,
                len: 1,
                abil: first,
            }
        } else if m.multi && !m.units {
            return None;
        } else {
            fixed_yield(cx, seat, slot, first)?
        };
        let creature = gx_view::chars::get(&cx.d.view(), usize::from(slot))
            .is_some_and(|e| gx_view::chars::types(&e) & crate::control::combat::ty::CREATURE != 0);
        if limit::over(Limit::Cands, n == MAX_CANDS) {
            return None;
        }
        *out.get_mut(n)? = Cand {
            key: u32::from(slot),
            creature,
            yield_,
        };
        n += 1;
    }
    Some((n, steady))
}

/// Per-collection stack memo of verified pure-ops 1-unit plain `{T}` mana
/// abilities (strictly `ADD_MANA` + `RET`, never painlands or side effects).
pub(super) struct MechMemo {
    keys: [u32; 8],
    words: [u32; 8],
    len: u8,
    next: u8,
}

impl MechMemo {
    #[inline]
    pub(super) const fn new() -> Self {
        Self {
            keys: [u32::MAX; 8],
            words: [0; 8],
            len: 0,
            next: 0,
        }
    }

    #[inline(always)]
    const fn key(card: u16, face: u8, i: u8) -> u32 {
        (card as u32) << 16 | (face as u32) << 8 | i as u32
    }

    #[inline(always)]
    pub(super) fn get(&self, card: u16, face: u8, i: u8) -> Option<u32> {
        let n = usize::from(self.len).min(8);
        if n == 0 {
            return None;
        }
        let k = Self::key(card, face, i);
        for (&ek, &w) in self.keys.get(..n)?.iter().zip(self.words.get(..n)?.iter()) {
            if ek == k {
                return Some(w);
            }
        }
        None
    }

    #[inline(always)]
    pub(super) fn note(&mut self, card: u16, face: u8, i: u8, word: u32) {
        let at = usize::from(self.next) & 7;
        if let (Some(k), Some(w)) = (self.keys.get_mut(at), self.words.get_mut(at)) {
            *k = Self::key(card, face, i);
            *w = word;
        }
        if usize::from(self.len) < 8 {
            self.len += 1;
        }
        self.next = self.next.wrapping_add(1);
    }
}

/// Face of a battlefield slot and whether printed abilities apply (no `LOST_ALL`).
#[inline]
pub(super) fn slot_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> (Option<(u16, u8)>, bool) {
    let prog = cx.env.derive.prog;
    let at =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .copied()
            .and_then(|s| {
                let v = cx.d.view();
                let copies = gx_view::chars::copies(v.ce_orders);
                gx_view::chars::ability_face(prog, copies, &s, v.chars, usize::from(slot))
            });
    let pre_ok = at.is_some()
        && gx_view::chars::flags_at(cx.d.view().chars, usize::from(slot))
            & gx_view::chars::ch_flag::LOST_ALL
            == 0;
    (at, pre_ok)
}

/// Decodes ability `i` of `slot` reusing `at` and `pre_ok`, returning whether printed.
#[inline]
pub(super) fn ability_at<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'p, '_, J, L, G, C>,
    at: Option<(u16, u8)>,
    pre_ok: bool,
    slot: u16,
    i: u8,
) -> Option<(gx_prog::spell::Ability<'p>, bool)> {
    let prog = cx.env.derive.prog;
    if pre_ok
        && let Some((c, f)) = at
        && let Some(ab) = prog.ability(c, f, i)
    {
        return Some((ab, true));
    }
    if crate::control::activate::plain::mana_grants_ignored() {
        return None;
    }
    gx_view::act_sets::ability_at(prog, &cx.d.view(), at, usize::from(slot), i)
        .map(|ab| (ab, false))
}

/// Verified pure-ops 1-unit plain `{T}` mana word (matches `plain::is_plain`
/// plus autopay rule 1 `pure_ops_admit`, rejecting side-effect ops).
pub(super) fn plain_pure_one_unit(
    prog: &dyn gx_view::derive::Program,
    ab: &gx_prog::spell::Ability<'_>,
) -> Option<u32> {
    use gx_prog::op::{Instr, Opcode};
    let r = ab.effect.routine;
    if !ab.mana
        || !ab.tap
        || ab.cost != [0; 8]
        || !ab.costs.is_empty()
        || ab.identity != 0
        || ab.zone != 0
        || ab.effect.timing != gx_prog::spell::Timing::Instant
        || !ab.effect.targets.is_empty()
        || (prog.has_cases() && prog.ability_requires_solved(r))
        || (prog.has_class_levels() && {
            let (min, up_to) = prog.ability_level_req(r);
            !(min <= 1 && up_to < 2)
        })
    {
        return None;
    }
    let mut found = None;
    for &op in ab.effect.ops {
        if let Some(w) = act_::yield_of(op, ab.effect.consts) {
            if found.is_some() {
                return None;
            }
            found = Some(w);
        } else if Instr::decode(op).map_or(true, |ins| ins.op != Opcode::Ret) {
            return None;
        }
    }
    let w = found?;
    let k = unit::key_of(w);
    ((w >> 16) & 0xff == 1
        && usize::from(unit::ty(k)) < unit::TYPES
        && mana::resolved(w, None) == Some(w))
    .then_some(w)
}

/// `{T}` readiness for a live battlefield slot (exact twin of `activate::pay::can_tap`).
#[inline]
pub(super) fn slot_can_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    use gx_state::zone::status;
    let Some(st) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.status)
    else {
        return false;
    };
    let v = cx.d.view();
    if st & status::TAPPED != 0
        && !crate::control::activate::pay::tapped_haste_point(&v, usize::from(slot))
    {
        return false;
    }
    if st & status::SICK == 0 {
        return true;
    }
    gx_view::chars::sig_at(&v, usize::from(slot)).is_none_or(|sig| {
        let types = ((sig >> gx_view::chars::sig::TYPES) & 0xffff) as u16;
        types & crate::control::combat::ty::CREATURE == 0
            || ((sig >> gx_view::chars::sig::KEYWORDS) as u64) & gx_view::chars::kw::HASTE != 0
    })
}

#[inline(always)]
pub(super) fn apply_plain_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    m: &mut Mech,
    (slot, i, w, snow, admit): (u16, u8, u32, bool, u128),
) {
    let k = unit::key_of(mana::with_snow(w, snow));
    if mana::admits(admit, k) && slot_can_tap(cx, slot) {
        record_ability(m, i, Some(k));
    }
}

#[inline(always)]
pub(super) fn record_ability(m: &mut Mech, i: u8, unit_key: Option<u16>) {
    if m.first.is_some() {
        m.multi = true;
    } else {
        m.first = Some(i);
    }
    match unit_key {
        Some(k) => {
            let t = usize::from(unit::ty(k));
            if m.mask & (1 << t) == 0
                && let (Some(a), Some(key)) = (m.abil.get_mut(t), m.keys.get_mut(t))
            {
                *a = i;
                *key = k;
            }
            m.mask |= 1 << t;
        }
        None => m.units = false,
    }
}

fn sort_by_key(cands: &[Cand], order: &mut [u8]) {
    order.sort_unstable_by_key(|&i| (cands.get(usize::from(i)).map_or(u32::MAX, |c| c.key), i));
}

/// Merges a candidate's yield into `supply`; returns `false` if a fixed word
/// could not fit into `supply.cells` or `supply.flex` was full.
fn add_cand(supply: &mut Supply, cand: &Cand) -> bool {
    match cand.yield_ {
        Yield::Fixed { words, len, .. } => words
            .iter()
            .take(usize::from(len))
            .fold(true, |ok, &w| ok & merge_checked(&mut supply.cells, w)),
        Yield::Flex { rest, mask, .. } => supply.flex.push(rest, mask),
    }
}

fn merge_checked(cells: &mut [u32; unit::CELLS], w: u32) -> bool {
    let key = unit::key_of(w);
    if (w >> 16) & 0xff == 0 || unit::ty(key) == unit::NO_TYPE {
        return true;
    }
    let fits = cells
        .iter()
        .any(|&c| unit::count(c) == 0 || unit::key_of(c) == key);
    if fits {
        mana::merge(cells, w);
    }
    fits
}

/// Finds the canonical paying subset of `cands` for `pips` given `pool`.
///
/// Writes `true` into `out[i]` for each chosen `cands[i]` (and `false`
/// elsewhere) and returns the number of chosen candidates. Returns `None` if
/// `cands.len() > MAX_CANDS`, `out.len() < cands.len()`, no subset pays, or
/// the [`MAX_NODES`]-node search budget is exceeded.
pub fn best(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    out: &mut [bool],
) -> Option<usize> {
    best_admit(pool, pips, cands, 0, out)
}

/// Like [`best`], admitting mana units permitted by `admit` (CR 106.6).
pub fn best_admit(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    admit: u128,
    out: &mut [bool],
) -> Option<usize> {
    if cands.len() > MAX_CANDS || out.len() < cands.len() {
        return None;
    }
    for b in out.iter_mut() {
        *b = false;
    }
    if mana::pays(&Supply::of(*pool), pips, admit) {
        return Some(0);
    }
    if cands.is_empty() {
        return None;
    }
    let mut search = Search::new(pool, pips, cands, admit);
    let (mut mask, count) = search.run(Acc::of_pool(pool, admit))?;
    while mask != 0 {
        let i = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        if let Some(st) = search.stats.get(i)
            && let Some(slot) = out.get_mut(usize::from(st.orig))
        {
            *slot = true;
        }
    }
    Some(count)
}

/// What [`each_minimal_tally`] found and what it cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Minimal {
    /// Distinct minimal masks written to the caller's array (ascending).
    pub plans: usize,
    /// Search nodes visited.
    pub nodes: u32,
    /// The [`MAX_NODES`] budget stopped the walk before it finished.
    pub budget: bool,
    /// [`MAX_PLANS`] masks were kept and the walk stopped there.
    pub full: bool,
}

/// Records every inclusion-minimal paying subset of `cands` for `pips` given
/// `pool` into `out`, one bitmask over the ORIGINAL `cands` indices each.
///
/// Walks the same (non-creature, creature) source targets in the same order
/// as [`best`] and, at each paying leaf, keeps the mask only when no mask
/// already kept is a subset of it, so the caller sees the distinct plans a
/// payment search would choose among — a leftover of untapped sources, not a
/// source order. The empty mask is the one plan when the pool already pays.
///
/// Returns the number of masks written (ascending), stopping at [`MAX_PLANS`]
/// masks or [`MAX_NODES`] nodes with what it found; `None` only where [`best`]
/// returns `None` for the candidate cap or an unpayable total.
pub fn each_minimal(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    admit: u128,
    out: &mut [u32; MAX_PLANS],
) -> Option<usize> {
    each_minimal_tally(pool, pips, cands, admit, out).map(|m| m.plans)
}

/// [`each_minimal`], also reporting the nodes it visited and how it stopped.
pub fn each_minimal_tally(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    admit: u128,
    out: &mut [u32; MAX_PLANS],
) -> Option<Minimal> {
    if cands.len() > MAX_CANDS {
        return None;
    }
    if mana::pays(&Supply::of(*pool), pips, admit) {
        out[0] = 0;
        return Some(Minimal {
            plans: 1,
            nodes: 0,
            budget: false,
            full: false,
        });
    }
    if cands.is_empty() {
        return None;
    }
    let mut search = Search::new(pool, pips, cands, admit);
    let found = search.all_minimal(Acc::of_pool(pool, admit))?;
    let mut plans = 0usize;
    for &mask in found.masks.iter().take(found.len) {
        let mut orig = 0u32;
        let mut bits = mask;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            if let Some(st) = search.stats.get(i) {
                orig |= 1u32 << u32::from(st.orig);
            }
        }
        if let Some(dst) = out.get_mut(plans) {
            *dst = orig;
            plans += 1;
        }
    }
    if let Some(slice) = out.get_mut(..plans) {
        slice.sort_unstable();
    }
    Some(Minimal {
        plans,
        nodes: search.nodes(),
        budget: found.budget,
        full: found.full,
    })
}

/// Assigns a mana type to each chosen flexible source in `chosen` (the witness
/// the chosen set pays `pips` with, in ascending `key` order).
///
/// Writes the assigned mana type (`0..unit::TYPES`) into `types_out[i]` for
/// each chosen flexible candidate `cands[i]`, and `unit::NO_TYPE` for fixed
/// and unchosen candidates. Returns `true` iff `chosen` pays `pips` with
/// `pool`.
pub fn assign(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    chosen: &[bool],
    types_out: &mut [u8],
) -> bool {
    assign_admit(pool, pips, cands, chosen, 0, types_out)
}

/// Like [`assign`], admitting mana units permitted by `admit` (CR 106.6).
pub fn assign_admit(
    pool: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &[Cand],
    chosen: &[bool],
    admit: u128,
    types_out: &mut [u8],
) -> bool {
    let n = cands.len();
    if n > MAX_CANDS || chosen.len() < n || types_out.len() < n {
        return false;
    }
    for t in types_out.iter_mut() {
        *t = unit::NO_TYPE;
    }
    let mut order = [0u8; MAX_CANDS];
    let mut k = 0usize;
    for (i, &pick) in chosen.iter().enumerate().take(n) {
        if pick && let Some(dst) = order.get_mut(k) {
            *dst = i as u8;
            k += 1;
        }
    }
    if let Some(slice) = order.get_mut(..k) {
        sort_by_key(cands, slice);
    }
    let mut supply = Supply::of(*pool);
    let mut flex = [(0u8, 0u8); MAX_CANDS];
    let mut flex_n = 0usize;
    for &orig in order.iter().take(k) {
        let Some(c) = cands.get(usize::from(orig)) else {
            continue;
        };
        // Only a candidate that adds a flexible unit takes a place in `flex`,
        // so `flex[f]` stays the supply's unit `f`: a mask with no type bit
        // adds none (CR 106.5) and keeps `NO_TYPE`.
        let added = add_cand(&mut supply, c);
        if let Yield::Flex { mask, .. } = c.yield_
            && mask & TYPE_BITS != 0
            && added
            && let Some(slot) = flex.get_mut(flex_n)
        {
            *slot = (orig, mask & TYPE_BITS);
            flex_n += 1;
        }
    }
    let Some((_, ty)) = mana::plan_flex(&supply, pips, admit) else {
        return false;
    };
    for (f, &(orig, mask)) in flex.iter().take(flex_n).enumerate() {
        let assigned = ty.get(f).copied().unwrap_or(unit::NO_TYPE);
        let fallback = if mask != 0 {
            mask.trailing_zeros() as u8
        } else {
            unit::NO_TYPE
        };
        if let Some(dst) = types_out.get_mut(usize::from(orig)) {
            *dst = if usize::from(assigned) < unit::TYPES {
                assigned
            } else {
                fallback
            };
        }
    }
    true
}
