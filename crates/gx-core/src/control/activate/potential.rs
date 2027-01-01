//! `gx-core::control::activate::potential`: the mana an ability adds when it
//! is a constant, and a seat's potential mana (CR 601.2g, 605.3a, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

mod alts;
mod branch;
mod cache;
mod cells;
pub(in crate::control::activate) mod coupled;
pub(in crate::control::activate) mod each;
mod energy;
mod legs;
pub(in crate::control::activate) mod manatrig;
mod met;
mod one_pay;
pub mod proved;
mod slot;
pub(crate) mod surely;
mod word;
pub(crate) use alts::buckets;
pub use cells::plain_ability_word;
pub(in crate::control::activate) use cells::{MultiTrack, PlainLookup, lookup_plain, plain_word};
pub(crate) use cells::{plain_covers, potential_cells_only};
pub(crate) use coupled::{drop_takers, keeps_unit, tap_exclusive};
pub(crate) use energy::{own_spend, spend};
use legs::Budget;
pub(in crate::control) use legs::held::{self, HandFor};
pub(crate) use legs::{
    SkipSlots, buries, claimed_pools, digs, falls, has_tap_pool, never_falls, shares, takes_hand,
    takes_untapped, to_come, ways, zone_moves_replaced,
};
pub use met::Left;
pub(crate) use met::{Met, try_potential_met};
pub(crate) use one_pay::{pays_again, pays_for_life, pays_for_taps};
pub(crate) use slot::{MultiShape, SlotMana, life_cost, slot_mana, unmerge_unit};
use slot::{
    SourceKind, flex_unit_of, has_legged_free, lost_ab, source, source_tracked, source_with_want,
};
pub(crate) use word::yield_of;
pub(super) use word::{chosen_ty, others_mana, own_ops, settled, word_of, yield_chosen, yield_raw};

pub(super) use branch::{counted_without, least_branched, others_end, picked, resolved};
pub(crate) use branch::{counted_yield, fold_end};
use branch::{
    has_branch, is_flow_op, merge_branched, merge_counted, one_unit_branched, steady_count,
    unmerge_branched, unmerge_units,
};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, StepError, ability_of, each, mana_mask, try_ready, walk};
use crate::control::question::twice;
use crate::mana::{self, Supply};

/// Classification of one op for mana-potential scans (single opcode check;
/// decodes only `ADD_MANA`).
enum ManaOp {
    Add(u32),
    Branch,
    Other,
}

#[inline]
fn classify_op(op: Op, consts: &[u32], src: (u16, bool)) -> ManaOp {
    if let Some(w) = yield_chosen(op, consts, src) {
        ManaOp::Add(w)
    } else if is_flow_op(&op) {
        ManaOp::Branch
    } else {
        ManaOp::Other
    }
}

/// Result of reading one ability's unbranched constant `ADD_MANA` word.
pub(super) enum SingleAdd {
    /// Unbranched single constant `ADD_MANA` word `(key, amount >= 1)` with a
    /// valid mana type (`< unit::TYPES`).
    Const(u16, u8),
    /// Control-flow op encountered: not an unbranched single word, though
    /// [`branch::one_unit_branched`] may still establish a guaranteed single unit.
    Branched,
    /// Zero words, multiple words, non-constant `ADD_MANA`, or invalid type/amount.
    Other,
}

/// Reads an ability as a single unbranched constant `ADD_MANA` word in one
/// pass over its ops (used by [`alts::Alts::note`] for sources with `>= 2`
/// ready cost-free mana abilities).
pub(super) fn single_add(ab: &Ability<'_>, src: (u16, bool)) -> SingleAdd {
    use gx_prog::op::Opcode;
    let mut out = None;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, src) {
            ManaOp::Add(w) => {
                let k = unit::key_of(w);
                let n = ((w >> 16) & 0xff) as u8;
                if out.is_some() || n == 0 || usize::from(unit::ty(k)) >= unit::TYPES {
                    return if has_branch(ab.effect.ops) {
                        SingleAdd::Branched
                    } else {
                        SingleAdd::Other
                    };
                }
                out = Some((k, n));
            }
            ManaOp::Branch if has_branch(ab.effect.ops) => return SingleAdd::Branched,
            ManaOp::Branch | ManaOp::Other => {
                if op.is(Opcode::AddMana) {
                    return SingleAdd::Other;
                }
            }
        }
    }
    match out {
        Some((k, n)) => SingleAdd::Const(k, n),
        None => SingleAdd::Other,
    }
}

/// Whether `ab` is counted by the potential: no mana cost and only cost legs
/// the potential models (CR 118.3, 119.4, 122.6, 406.2, 601.2g, 605.1a).
pub(super) fn free(ab: &Ability<'_>) -> bool {
    let legs = ab.cost == [0; 8] && ab.costs.iter().all(|l| legs::is_free_leg(l.kind));
    // Units picked one after the other, as many as are counted then, are left to the search.
    legs && !each::counts(ab)
}

/// Adds every guaranteed constant `ADD_MANA` of `ab` to `cells` (exact sum for
/// unbranched routines; the yield of the arm a proved predicate takes, else the
/// minimum across `if / else` branches), and an unbranched one counted from the
/// board ([`merge_counted`], CR 605.3b).
pub(super) fn merge_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cells: &mut [u32; unit::CELLS],
    ab: &Ability<'_>,
    seat: u8,
    me: Option<u16>,
    src: (u16, bool),
) {
    let (mut first, mut counted) = (None, false);
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, src) {
            ManaOp::Add(w) => {
                if let Some(prev) = first.replace(w) {
                    if has_branch(ab.effect.ops) {
                        merge_branched(cx, cells, ab, seat, src);
                        return;
                    }
                    mana::merge(cells, prev);
                }
            }
            ManaOp::Branch if has_branch(ab.effect.ops) => {
                merge_branched(cx, cells, ab, seat, src);
                return;
            }
            ManaOp::Branch | ManaOp::Other => counted |= op.is(gx_prog::op::Opcode::AddMana),
        }
    }
    if let Some(w) = first {
        mana::merge(cells, w);
    }
    if counted {
        merge_counted(cx, cells, ab, seat, me, src.1);
    }
}

/// Subtracts every guaranteed constant `ADD_MANA` of `ab` from `cells`. Returns
/// `false` if any cell is saturated (`0xffff`), all cells are full, or a
/// matching cell lacks the subtracted units (callers fall back to a fresh
/// potential walk).
fn unmerge_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cells: &mut [u32; unit::CELLS],
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) -> bool {
    if cells.iter().any(|&c| unit::count(c) == 0xffff) || cells.iter().all(|&c| unit::count(c) > 0)
    {
        return false;
    }
    let mut next = *cells;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, src) {
            ManaOp::Add(w) => {
                if !unmerge_units(&mut next, unit::key_of(w), ((w >> 16) & 0xff) as u16) {
                    return if has_branch(ab.effect.ops) {
                        unmerge_branched(cx, cells, ab, seat, src)
                    } else {
                        false
                    };
                }
            }
            ManaOp::Branch if has_branch(ab.effect.ops) => {
                return unmerge_branched(cx, cells, ab, seat, src);
            }
            ManaOp::Branch | ManaOp::Other => {}
        }
    }
    *cells = next;
    true
}

/// Maximum single-ability fixed-cell sacrificing sources tracked inline for
/// O(1) removal in [`SlotPot`]. Past this count, removal falls back to
/// [`potential_into_without`].
const MAX_FIXED_SAC: usize = 32;

/// Full potential supply paired with per-slot provenance so the payment window
/// and automatic payment can obtain "potential without slot `s`" in O(1)
/// without rescanning the battlefield per candidate (CR 601.2g, 605.3a; #805).
pub(super) struct SlotPot {
    /// Full potential supply (pool + all unbarred sources).
    pub(super) full: Supply,
    /// `(slot, ability_index)` for single-ability sacrificing sources whose
    /// yield was merged directly into `full.cells`.
    fixed_sac: [(u16, u8); MAX_FIXED_SAC],
    fixed_sac_len: u8,
    /// Bitset of slots that contributed anything (fixed or flex) to `full`.
    contributed: [u32; super::SLOT_WORDS],
    /// Bitset of slots that contributed a counted flexible unit to `full.flex`.
    flex_contributed: [u32; super::SLOT_WORDS],
    /// True if any source overflowed `mana::FLEX`/`mana::MULTI` buckets or a
    /// bucket's `u8::MAX` count, was approximated, or went into `full.multi`,
    /// forcing `without_slot` to fall back to `try_potential_into_without`.
    overflowed: bool,
}

impl SlotPot {
    /// Empty, unbuilt slot potential.
    pub(super) const fn empty() -> Self {
        Self {
            full: Supply::of([0; unit::CELLS]),
            fixed_sac: [(0, 0); MAX_FIXED_SAC],
            fixed_sac_len: 0,
            contributed: [0; super::SLOT_WORDS],
            flex_contributed: [0; super::SLOT_WORDS],
            overflowed: false,
        }
    }

    fn mark_contributed(&mut self, slot: u16) {
        if let Some(w) = self.contributed.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
    }

    fn has_contributed(&self, slot: u16) -> bool {
        self.contributed
            .get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }

    fn mark_flex(&mut self, slot: u16) {
        if let Some(w) = self.flex_contributed.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
    }

    fn is_flex(&self, slot: u16) -> bool {
        self.flex_contributed
            .get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }

    fn record_fixed_sac(&mut self, slot: u16, ab_idx: u8) {
        let i = usize::from(self.fixed_sac_len);
        if let Some(dst) = self.fixed_sac.get_mut(i) {
            *dst = (slot, ab_idx);
            self.fixed_sac_len += 1;
        }
    }

    /// Populates `self` with one pass over `seat`'s mana sources, excluding
    /// `bar`'s reserved source and barred sacrifice legs.
    pub(super) fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        bar: &super::Bar,
    ) -> Result<(), StepError> {
        self.full.cells = mana::pool(cx.g, seat);
        self.full.flex.len = 0;
        self.full.multi.len = 0;
        self.full.coupled.len = 0;
        self.fixed_sac_len = 0;
        self.contributed = [0; super::SLOT_WORDS];
        self.flex_contributed = [0; super::SLOT_WORDS];
        self.overflowed = false;
        let skip = bar.reserved();
        let lost = bar.lost.as_ref();
        let has_flex = cx.env.derive.prog.features().flex_mana;
        let note = coupled::begin(cx);
        let mut budget = Budget::with_skip(bar.owed, &skip, bar.outer_reserved());
        each(cx, seat, true, |cx, slot| {
            if skip == Some(slot) {
                return Ok(true);
            }
            if !has_flex {
                let (prog, mut want, mut saw) = (cx.env.derive.prog, mana_mask(cx, slot)?, 0u8);
                while want != 0 {
                    let i = want.trailing_zeros() as u8;
                    want &= want - 1;
                    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                        break;
                    };
                    if lost_ab(cx, lost, slot, &ab)
                        || !coupled::free_or_mark(&ab, &mut saw)
                        || !try_ready(cx, seat, slot, &ab, true)?
                    {
                        continue;
                    }
                    coupled::note(cx, slot, saw);
                    if each::fixed(cx, slot, want, &ab) {
                        self.mark_contributed(slot);
                        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
                        merge_all(cx, &mut self.full.cells, &ab, seat, Some(slot), src);
                    } else {
                        self.add_source(cx, seat, slot, lost, &mut budget)?;
                    }
                    return Ok(true);
                }
                coupled::note(cx, slot, saw);
                return Ok(true);
            }
            self.add_source(cx, seat, slot, lost, &mut budget)?;
            Ok(true)
        })?;
        self.overflowed |= budget.touched();
        let seen = coupled::end(cx, note);
        if seen != [0; 2] {
            coupled::fill(
                cx,
                seat,
                ([skip, None], lost),
                seen,
                &mut budget,
                &mut self.full,
            )?;
            self.overflowed |= self.full.coupled.len != 0;
        }
        if cx.env.derive.prog.has_mana_trigger() {
            // CR 106.12a: a trigger in play prevents O(1) removal; `without_slot` recomputes.
            let full = &mut self.full;
            self.overflowed |= manatrig::bonus(
                cx,
                seat,
                [skip, None],
                (lost, bar.outer_reserved()),
                bar.spends(0),
                full,
            )?
            .is_some();
        }
        Ok(())
    }

    fn add_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        lost: Option<&super::bar::Lost>,
        budget: &mut Budget<'_>,
    ) -> Result<(), StepError> {
        let before_approx = cx.env.mana_approx;
        let kind = source_tracked(cx, seat, slot, lost, budget, &mut self.full)?;
        if cx.env.mana_approx > before_approx {
            self.overflowed = true;
        }
        match kind {
            SourceKind::None => {}
            SourceKind::Flex => {
                self.mark_contributed(slot);
                self.mark_flex(slot);
            }
            SourceKind::Multi => {
                self.mark_contributed(slot);
                self.overflowed = true;
            }
            SourceKind::Fixed { ab_idx, single_sac } => {
                self.mark_contributed(slot);
                if single_sac {
                    self.record_fixed_sac(slot, ab_idx);
                }
            }
        }
        Ok(())
    }

    /// Returns the supply with `slot` removed in O(1) when exact, else `Ok(None)`
    /// (caller falls back to [`try_potential_into_without`]).
    pub(super) fn without_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        lost: Option<&super::bar::Lost>,
    ) -> Result<Option<Supply>, StepError> {
        if self.overflowed {
            return Ok(None);
        }
        if !self.has_contributed(slot) {
            return Ok(Some(self.full));
        }
        if self.is_flex(slot) {
            let Some((key, mask)) = flex_unit_of(cx, seat, slot, lost)? else {
                return Ok(None);
            };
            let mut s = self.full;
            return Ok(s.flex.remove_one(key, mask).then_some(s));
        }
        let f_len = usize::from(self.fixed_sac_len);
        let Some(ab_idx) = self
            .fixed_sac
            .get(..f_len)
            .and_then(|s| s.iter().find(|&&(u, _)| u == slot))
            .map(|&(_, i)| i)
        else {
            return Ok(None);
        };
        let prog = cx.env.derive.prog;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, ab_idx) else {
            return Ok(None);
        };
        let mut s = self.full;
        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
        Ok(unmerge_all(cx, &mut s.cells, &ab, seat, src).then_some(s))
    }
}

/// The one unit `ab` guarantees, when it adds exactly one unit of one type.
pub(crate) fn one_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    snow: bool,
) -> Option<u16> {
    let mut out = None;
    let src = (u16::from(unit::NO_TYPE), snow);
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, src) {
            ManaOp::Add(w) => {
                let k = unit::key_of(w);
                if out.is_some() || (w >> 16) & 0xff != 1 || usize::from(unit::ty(k)) >= unit::TYPES
                {
                    return if has_branch(ab.effect.ops) {
                        one_unit_branched(cx, ab, seat, src)
                    } else {
                        None
                    };
                }
                out = Some(k);
            }
            ManaOp::Branch if has_branch(ab.effect.ops) => {
                return one_unit_branched(cx, ab, seat, src);
            }
            ManaOp::Branch | ManaOp::Other => {}
        }
    }
    out
}

/// `seat`'s pool plus what its untapped mana sources could add now (CR
/// 601.2g, 605.3a). Each source's mana abilities with no cost but `{T}`
/// (and optional self-sacrifice or control-restriction legs) are read in index
/// order.
///
/// - **One ready ability:** its constant `ADD_MANA` amounts are fixed units in
///   `s.cells`.
/// - **Two or more, each adding one unit of the same restriction key:** one
///   counted flexible unit `(key, mask)` in `s.flex` (106.1, the choice of a
///   colour is the choice of an ability; 106.6, one unit carries one class).
/// - **Two or more constant single-word `ADD_MANA` abilities** with multiple
///   units, unequal amounts, or distinct restriction keys: duplicate keys keep
///   the larger amount; a single dominating key merges into `s.cells`, and
///   `2..=mana::ALTS` keys push into a counted [`mana::Multi`] bucket in
///   `s.multi` (up to [`mana::MULTI`] distinct buckets, `u8::MAX` identical
///   sources per bucket).
/// - **Declared limits** (counted in `env.mana_approx`, falling back to the
///   first ability in `s.cells` so no listed cast is unpayable): past
///   [`mana::FLEX`] distinct flex buckets (or 255 in one bucket), past
///   [`mana::MULTI`] distinct multi buckets (or 255 in one bucket), past
///   [`mana::ALTS`] distinct keys on a multi source, or any multi alternative
///   that is not a single unbranched constant `ADD_MANA` word (branched,
///   multiple `ADD_MANA` ops, or a non-constant register amount). One-unit
///   mixed-class sources past `mana::ALTS` keys fall back to per-class
///   `s.flex` buckets.
///
/// With `Features::flex_mana` false every source has at most one cost-free
/// ability, and the scan stops at the first as it always did: no mask, no
/// extra ability read. A source whose first ready ability has a self-sacrifice
/// or control-restriction leg is read as with flexible sources even then (the
/// flag counts only cost-free abilities without sacrifice legs).
pub fn potential<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Supply {
    let mut s = Supply::of([0; unit::CELLS]);
    potential_into(cx, seat, &mut s);
    s
}

/// Fallible [`potential`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_potential<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Supply, StepError> {
    let mut s = Supply::of([0; unit::CELLS]);
    try_potential_into(cx, seat, &mut s)?;
    Ok(s)
}

/// [`potential`] written into `s` in place (a listing keeps one, so the
/// supply is never copied).
pub fn potential_into<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
) {
    let _ = try_potential_into(cx, seat, s);
}

/// Fallible [`potential_into`]: propagates view-pool capacity stalls (D5),
/// serving from `derived.mana_potential`'s per-seat `SeatSupply` cache when fresh.
#[inline]
pub(crate) fn try_potential_into<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
) -> Result<(), StepError> {
    let mut met = Met::new();
    try_potential_met(cx, seat, s, &mut met, None).map(|_| ())
}

/// [`potential_into`] less the source in slot `skip`: what `seat` could pay
/// with when that permanent cannot tap for mana because its own `{T}` cost
/// is still to be paid (CR 601.2h, 602.5a).
pub fn potential_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: u16,
    s: &mut Supply,
) {
    potential_into_except(cx, seat, Some(skip), s);
}

/// [`potential_into`], leaving out the slot `skip` names.
pub fn potential_into_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: Option<u16>,
    s: &mut Supply,
) {
    potential_into_without(cx, seat, ([skip, None], None), s);
}

/// [`potential_into`] leaving out what `bar` bars: the reserved `{T}`
/// source and the sacrifice abilities of sources a chosen cost leg needs
/// (CR 601.2h, 602.2b).
pub fn potential_into_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &super::Bar,
    s: &mut Supply,
) {
    let _ = try_potential_into_bar(cx, seat, bar, s);
}

/// Fallible [`potential_into_bar`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_potential_into_bar<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &super::Bar,
    s: &mut Supply,
) -> Result<(), StepError> {
    if bar.is_open() {
        return try_potential_into(cx, seat, s);
    }
    try_potential_into_without_life(
        cx,
        seat,
        (
            [bar.reserved(), None],
            bar.lost.as_ref(),
            bar.outer_reserved(),
        ),
        bar.spends(0),
        (s, None, None),
    )
}

/// [`potential_into`], leaving out the two slots in `skip` (a source that is
/// about to be sacrificed and an activation's reserved `{T}` source) and
/// the sacrifice abilities of every slot of the set `lost`.
pub fn potential_into_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): ([Option<u16>; 2], Option<&super::bar::Lost>),
    s: &mut Supply,
) {
    let _ = try_potential_into_without(cx, seat, (skip, lost), s);
}

/// Fallible [`potential_into_without`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_potential_into_without<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    S: SkipSlots,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): (S, Option<&super::bar::Lost>),
    s: &mut Supply,
) -> Result<(), StepError> {
    try_potential_into_without_life(cx, seat, (skip, lost, None), (0, 0), (s, None, None))
}

/// What a walk starts from: the life already committed (CR 119.4), the
/// energy counters of the seat's one count (CR 118.10, 107.14: the energy an
/// ability's own cost takes is not there for a mana ability to pay), and the
/// one payment, total and `admit` mask, it counts for, if any
/// (`LifeBudget::only`), and the one source that chooses otherwise, if any
/// (`one_pay::pays_for_taps`). A pair `(life, energy)` counts for every payment.
#[derive(Clone, Copy)]
pub(crate) struct Extra {
    life: u32,
    energy: u32,
    only: Option<(gx_prog::spell::Pips, u128)>,
    alt: Option<(u16, bool)>,
}

impl From<(u32, u32)> for Extra {
    #[inline]
    fn from((life, energy): (u32, u32)) -> Self {
        Self {
            life,
            energy,
            only: None,
            alt: None,
        }
    }
}

impl Extra {
    /// The walk's budget, leaving out the slots `skip` names and `outer`.
    #[inline]
    fn budget(self, skip: &dyn legs::SkipCheck, outer: Option<super::costs::Outer>) -> Budget<'_> {
        let mut b = Budget::with_skip(self.life, skip, outer).spent_energy(self.energy);
        b.life.only = self.only;
        b.alt(self.alt).settles()
    }
}

/// [`try_potential_into_without`] from `extra` ([`Extra`]), with `outer`
/// reserved from inner pool legs (`costs::outer::reserved`), and what the walk
/// met into `met`, if the caller asks.
#[inline]
pub(crate) fn try_potential_into_without_life<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    S: SkipSlots,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost, outer): (S, Option<&super::bar::Lost>, Option<super::costs::Outer>),
    extra: impl Into<Extra>,
    (s, met, memo): (
        &mut Supply,
        Option<&mut Met>,
        Option<&mut super::plain::Memo>,
    ),
) -> Result<(), StepError> {
    let extra: Extra = extra.into();
    let mut local = super::plain::Memo::new();
    let memo = memo.unwrap_or(&mut local);
    s.cells = mana::pool(cx.g, seat);
    (s.flex.len, s.multi.len, s.coupled.len) = (0, 0, 0);
    let note = coupled::begin(cx);
    let mut budget = extra.budget(&skip, outer);
    if !cx.env.derive.prog.features().flex_mana {
        walk(cx, seat, true, true, |cx, slot, want| {
            if !skip.skipped(slot) {
                nonflex_source(cx, (seat, slot, want), lost, &mut budget, s, memo)?;
            }
            Ok(true)
        })?;
    } else {
        walk(cx, seat, true, true, |cx, slot, want| {
            if !skip.skipped(slot) {
                cells::flex_source(cx, (seat, slot, want), lost, &mut budget, s, memo)?;
            }
            Ok(true)
        })?;
    }
    budget.settle(cx, seat, lost, s)?;
    let seen = coupled::end(cx, note);
    if seen != [0; 2] {
        coupled::fill(cx, seat, (skip, lost), seen, &mut budget, s)?;
    }
    // CR 106.12a: each untapped source of a type a "tapped for mana" trigger of
    // `seat` hears adds that row's mana again; one test without such a card.
    let triggers = manatrig::bonus(cx, seat, skip, (lost, outer), (extra.life, extra.energy), s)?;
    let tight = budget.life.touched && met.is_some() && twice::life_short(cx, seat, 0);
    Met::note(met, &budget, (triggers, tight));
    Ok(())
}

#[inline(always)]
fn nonflex_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, mut want): (u8, u16, u64),
    lost: Option<&super::bar::Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
    memo: &mut super::plain::Memo,
) -> Result<(), StepError> {
    let (prog, mut saw) = (cx.env.derive.prog, 0u8);
    let at = super::plain::face_of(cx.g, &*cx.d, prog, slot);
    let (card, face) = at.unwrap_or((0, u8::MAX));
    let pre_ok = at.is_some()
        && gx_view::chars::flags_at(
            gx_view::derive::Buffer::view(&*cx.d).chars,
            usize::from(slot),
        ) & gx_view::chars::ch_flag::LOST_ALL
            == 0;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let w = match cells::lookup_plain(cx, seat, (card, face, i), pre_ok, memo) {
            cells::PlainLookup::Word(w) => w,
            cells::PlainLookup::Skip => continue,
            lookup => {
                let Some((ab, own)) = super::plain::ability_in(cx, at, slot, i) else {
                    break;
                };
                let w = matches!(lookup, cells::PlainLookup::Miss)
                    .then(|| cells::plain_word(prog, &ab).filter(|_| own))
                    .flatten();
                let Some(w) = w else {
                    if lost_ab(cx, lost, slot, &ab)
                        || !coupled::free_or_mark(&ab, &mut saw)
                        || !try_ready(cx, seat, slot, &ab, true)?
                    {
                        continue;
                    }
                    coupled::note(cx, slot, saw);
                    if each::fixed(cx, slot, want, &ab) {
                        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
                        merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
                    } else {
                        source(cx, seat, slot, lost, budget, s)?;
                    }
                    return Ok(());
                };
                memo.note(super::plain::key(card, face, i), w);
                w
            }
        };
        if lost.is_some_and(|l| super::bar::lost_bit(l, 1, slot)) || !super::pay::can_tap(cx, slot)
        {
            continue;
        }
        coupled::note(cx, slot, saw);
        if want == 0 || !has_legged_free(cx, slot, want) {
            mana::merge(
                &mut s.cells,
                mana::with_snow(w, mana::slot_is_snow(&*cx.d, slot)),
            );
        } else {
            source(cx, seat, slot, lost, budget, s)?;
        }
        return Ok(());
    }
    coupled::note(cx, slot, saw);
    Ok(())
}
