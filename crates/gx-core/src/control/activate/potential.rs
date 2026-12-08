//! `gx-core::control::activate::potential`: the mana an ability adds when it
//! is a constant, and a seat's potential mana (CR 601.2g, 605.3a, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

mod alts;
mod branch;
mod cells;
mod coupled;
mod manatrig;
pub mod proved;
mod slot;
pub(crate) use alts::buckets;
pub(crate) use cells::potential_cells_only;
pub(crate) use slot::{SlotMana, slot_mana, unmerge_unit};
use slot::{SourceKind, flex_unit_of, lost_ab, source, source_tracked};

pub(crate) use branch::counted_yield;
use branch::{
    has_branch, is_flow_op, merge_branched, merge_counted, one_unit_branched, unmerge_branched,
    unmerge_units,
};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Ctx, GameStore, MAX_ABILITIES, StepError, ability_of, each, mana_mask, try_ready, walk,
};
use crate::mana::{self, Supply};

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs).
pub(crate) fn yield_of(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    if !op.is(Opcode::AddMana) {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// `yield_of` with `chosen` applied (CR 607.2, 106.1): a word of the colour
/// the source chose resolves to it, and a source that chose none
/// ([`unit::NO_TYPE`]) adds no such word at all (CR 106.5).
#[inline]
fn yield_chosen(
    op: gx_prog::op::d02_ir_program_filters::Op,
    consts: &[u32],
    chosen: u8,
) -> Option<u32> {
    let w = yield_of(op, consts)?;
    mana::resolved(w, (chosen < unit::TYPES as u8).then_some(chosen))
}

/// The colour index the permanent in `slot` chose as it entered, as the mana
/// type nibble a `mana::CHOSEN` word resolves to (CR 607.2), or
/// [`unit::NO_TYPE`] when it chose none (CR 106.5).
pub(super) fn chosen_ty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u8 {
    crate::chosen::chosen_colour(cx.g, usize::from(slot)).unwrap_or(unit::NO_TYPE)
}

/// Classification of one op for mana-potential scans (single opcode check;
/// decodes only `ADD_MANA`).
enum ManaOp {
    Add(u32),
    Branch,
    Other,
}

#[inline]
fn classify_op(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32], chosen: u8) -> ManaOp {
    if let Some(w) = yield_chosen(op, consts, chosen) {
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
pub(super) fn single_add(ab: &Ability<'_>, chosen: u8) -> SingleAdd {
    use gx_prog::op::Opcode;
    let mut out = None;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, chosen) {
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
            ManaOp::Branch => return SingleAdd::Branched,
            ManaOp::Other => {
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

/// Whether `ab` is counted by the potential: no mana cost and no cost part
/// past `{T}` but sacrificing its own source (CR 605.3a, 601.2g: the window
/// activates it and the sacrifice is part of its cost, 602.2b). An
/// "activate only if ..." leg is a restriction, not a payment, so it does
/// not make a mana ability non-free (CR 605.1a); `ready` still checks it.
/// Any other part (a mana cost, life, a chosen sacrifice or discard) makes
/// a coupled source or needs a choice inside payment, and is left out.
pub(super) fn free(ab: &Ability<'_>) -> bool {
    use gx_prog::spell::leg;
    ab.cost == [0; 8]
        && ab
            .costs
            .iter()
            .all(|l| matches!(l.kind, leg::SACRIFICE_SELF | leg::REQUIRES_CONTROL))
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
    chosen: u8,
) {
    let (mut first, mut counted) = (None, false);
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, chosen) {
            ManaOp::Add(w) => {
                if let Some(prev) = first.replace(w) {
                    if has_branch(ab.effect.ops) {
                        merge_branched(cx, cells, ab, seat, chosen);
                        return;
                    }
                    mana::merge(cells, prev);
                }
            }
            ManaOp::Branch => {
                merge_branched(cx, cells, ab, seat, chosen);
                return;
            }
            ManaOp::Other => counted |= op.is(gx_prog::op::Opcode::AddMana),
        }
    }
    if let Some(w) = first {
        mana::merge(cells, w);
    }
    if counted {
        merge_counted(cx, cells, ab, seat);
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
    chosen: u8,
) -> bool {
    if cells.iter().any(|&c| unit::count(c) == 0xffff) || cells.iter().all(|&c| unit::count(c) > 0)
    {
        return false;
    }
    let mut next = *cells;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, chosen) {
            ManaOp::Add(w) => {
                if !unmerge_units(&mut next, unit::key_of(w), ((w >> 16) & 0xff) as u16) {
                    return if has_branch(ab.effect.ops) {
                        unmerge_branched(cx, cells, ab, seat, chosen)
                    } else {
                        false
                    };
                }
            }
            ManaOp::Branch => return unmerge_branched(cx, cells, ab, seat, chosen),
            ManaOp::Other => {}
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
        // CR 106.12a: with a "tapped for mana" trigger the supply is not the
        // sum of its sources, so every `without_slot` recomputes.
        self.overflowed = cx.env.derive.prog.has_mana_trigger();
        let skip = bar.reserved();
        let lost = bar.lost.as_ref();
        let has_flex = cx.env.derive.prog.features().flex_mana;
        let note = coupled::begin(cx);
        each(cx, seat, true, |cx, slot| {
            if skip == Some(slot) {
                return Ok(true);
            }
            if !has_flex {
                let (prog, mut want, mut saw) = (cx.env.derive.prog, mana_mask(cx, slot)?, false);
                while want != 0 {
                    let i = want.trailing_zeros() as u8;
                    want &= want - 1;
                    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                        break;
                    };
                    if lost_ab(lost, slot, &ab)
                        || !coupled::free_or_mark(&ab, &mut saw)
                        || !try_ready(cx, seat, slot, &ab, true)?
                    {
                        continue;
                    }
                    if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                        self.mark_contributed(slot);
                        let chosen = chosen_ty(cx, slot);
                        merge_all(cx, &mut self.full.cells, &ab, seat, chosen);
                    } else {
                        self.add_source(cx, seat, slot, lost)?;
                    }
                    return Ok(true);
                }
                coupled::note(cx, slot, saw);
                return Ok(true);
            }
            self.add_source(cx, seat, slot, lost)?;
            Ok(true)
        })?;
        if coupled::end(cx, note) {
            coupled::fill(cx, seat, ([skip, None], lost), &mut self.full)?;
            self.overflowed |= self.full.coupled.len != 0;
        }
        if cx.env.derive.prog.has_mana_trigger() {
            manatrig::bonus(cx, seat, [skip, None], lost, &mut self.full.cells)?;
        }
        Ok(())
    }

    fn add_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        lost: Option<&super::bar::Lost>,
    ) -> Result<(), StepError> {
        let before_approx = cx.env.mana_approx;
        let kind = source_tracked(cx, seat, slot, lost, &mut self.full)?;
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
        if !self.has_contributed(slot) {
            return Ok(Some(self.full));
        }
        if self.overflowed {
            return Ok(None);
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
        let chosen = chosen_ty(cx, slot);
        Ok(unmerge_all(cx, &mut s.cells, &ab, seat, chosen).then_some(s))
    }
}

/// The one unit `ab` guarantees, when it adds exactly one unit of one type.
pub(crate) fn one_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts, unit::NO_TYPE) {
            ManaOp::Add(w) => {
                let k = unit::key_of(w);
                if out.is_some() || (w >> 16) & 0xff != 1 || usize::from(unit::ty(k)) >= unit::TYPES
                {
                    return if has_branch(ab.effect.ops) {
                        one_unit_branched(cx, ab, seat, unit::NO_TYPE)
                    } else {
                        None
                    };
                }
                out = Some(k);
            }
            ManaOp::Branch => return one_unit_branched(cx, ab, seat, unit::NO_TYPE),
            ManaOp::Other => {}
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
/// With `Program::has_flex_mana` false every source has at most one cost-free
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

/// Fallible [`potential_into`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_potential_into<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
) -> Result<(), StepError> {
    try_potential_into_without(cx, seat, ([None, None], None), s)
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
    try_potential_into_without(cx, seat, ([bar.reserved(), None], bar.lost.as_ref()), s)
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

/// A set of slots a supply walk leaves out.
///
/// The two-slot array is the common case (a reserved `{T}` source and the
/// source a cost leg is about to sacrifice); a slot bitmask names any number
/// of them, for the attackers whose tap (CR 508.1f) removes them from the
/// supply an attack cost must be paid from (CR 508.1g-508.1h).
pub(crate) trait SkipSlots: Copy {
    /// Whether `slot` is left out of the walk.
    fn skipped(&self, slot: u16) -> bool;
}

impl SkipSlots for [Option<u16>; 2] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.contains(&Some(slot))
    }
}

/// Up to four slots: the permanents an alternative cost taps together (CR
/// 601.2h) leave the supply the mana window is paid from.
impl SkipSlots for [Option<u16>; 4] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.contains(&Some(slot))
    }
}

impl SkipSlots for [u32; super::SLOT_WORDS] {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }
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
    s.cells = mana::pool(cx.g, seat);
    s.flex.len = 0;
    s.multi.len = 0;
    s.coupled.len = 0;
    let note = coupled::begin(cx);
    if !cx.env.derive.prog.features().flex_mana {
        // `try_ready` refuses a slot `seat` does not control on the
        // battlefield, so only the mana sources are asked for their
        // abilities, in slot order.
        let mut memo = super::plain::Memo::new();
        // The masked walk hands each source its `mana_mask` and skips one with none.
        walk(cx, seat, true, true, |cx, slot, mut want| {
            if skip.skipped(slot) {
                return Ok(true);
            }
            let (prog, mut saw) = (cx.env.derive.prog, false);
            // `ability_of` is `face_of` then `ability_at`; the face is read once.
            let at = super::plain::face_of(cx.g, &*cx.d, prog, slot);
            let (card, face) = at.unwrap_or((0, u8::MAX));
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let key = super::plain::key(card, face, i);
                let w = if let Some(w) = memo.get(key) {
                    w
                } else {
                    let Some((ab, own)) = super::plain::ability_in(&*cx.d, prog, at, slot, i)
                    else {
                        break;
                    };
                    let Some(w) = cells::plain_word(prog, &ab).filter(|_| own) else {
                        if lost_ab(lost, slot, &ab)
                            || !coupled::free_or_mark(&ab, &mut saw)
                            || !try_ready(cx, seat, slot, &ab, true)?
                        {
                            continue;
                        }
                        if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                            let chosen = chosen_ty(cx, slot);
                            merge_all(cx, &mut s.cells, &ab, seat, chosen);
                        } else {
                            // A sacrifice/restriction leg on this source: the flag may
                            // not count it, so read all alternatives, never just first.
                            source(cx, seat, slot, lost, s)?;
                        }
                        return Ok(true);
                    };
                    memo.note(key, w);
                    w
                };
                // A plain ability, decoded now or before (`cells::plain_word`):
                // `free`, barred only by the `{T}` half of `lost`, ready is `{T}`.
                if lost.is_some_and(|l| super::bar::lost_bit(l, 1, slot))
                    || !super::pay::can_tap(cx, slot)
                {
                    continue;
                }
                if want == 0 || !has_legged_free(cx, slot, want) {
                    mana::merge(&mut s.cells, w);
                } else {
                    source(cx, seat, slot, lost, s)?;
                }
                return Ok(true);
            }
            coupled::note(cx, slot, saw);
            Ok(true)
        })?;
    } else {
        let mut memo = super::plain::Memo::new();
        walk(cx, seat, true, true, |cx, slot, want| {
            if !skip.skipped(slot) {
                cells::flex_source(cx, (seat, slot, want), lost, s, &mut memo)?;
            }
            Ok(true)
        })?;
    }
    if coupled::end(cx, note) {
        coupled::fill(cx, seat, (skip, lost), s)?;
    }
    // CR 106.12a: each untapped source that taps for a type a "tapped for
    // mana" trigger of `seat` hears adds that row's mana again. Gated on the
    // program's flag, so a game with no such card pays one test.
    if cx.env.derive.prog.has_mana_trigger() {
        manatrig::bonus(cx, seat, skip, lost, &mut s.cells)?;
    }
    Ok(())
}

/// Whether any remaining ability bit in `want` on `slot` is a free mana
/// ability carrying a leg (`SACRIFICE_SELF` or `REQUIRES_CONTROL`).
fn has_legged_free<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mut want: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            break;
        };
        if ab.mana && free(&ab) && !ab.costs.is_empty() {
            return true;
        }
    }
    false
}
