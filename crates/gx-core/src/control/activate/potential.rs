//! `gx-core::control::activate::potential`: the mana an ability adds when it
//! is a constant, and a seat's potential mana (CR 601.2g, 605.3a, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

mod branch;
mod slot;

pub(crate) use slot::{SlotMana, slot_mana, unmerge_unit};

use branch::{
    has_branch, is_flow_op, merge_branched, one_unit_branched, unmerge_branched, unmerge_units,
};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, MAX_ABILITIES, ability_of, each, mana_mask, ready};
use crate::mana::{self, Supply};
use gx_view::chars;
use gx_view::derive::Buffer;

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs).
pub(crate) fn yield_of(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    if op.opcode != Opcode::AddMana as u8 {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// Classification of one op for mana-potential scans (single opcode check;
/// decodes only `ADD_MANA`).
enum ManaOp {
    Add(u32),
    Branch,
    Other,
}

#[inline]
fn classify_op(op: gx_prog::op::d02_ir_program_filters::Op, consts: &[u32]) -> ManaOp {
    if let Some(w) = yield_of(op, consts) {
        ManaOp::Add(w)
    } else if is_flow_op(op.opcode) {
        ManaOp::Branch
    } else {
        ManaOp::Other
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
/// unbranched routines; minimum across `if / else` branches otherwise).
pub(super) fn merge_all(cells: &mut [u32; unit::CELLS], ab: &Ability<'_>) {
    let mut first = None;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts) {
            ManaOp::Add(w) => {
                if let Some(prev) = first.replace(w) {
                    if has_branch(ab.effect.ops) {
                        merge_branched(cells, ab);
                        return;
                    }
                    mana::merge(cells, prev);
                }
            }
            ManaOp::Branch => {
                merge_branched(cells, ab);
                return;
            }
            ManaOp::Other => {}
        }
    }
    if let Some(w) = first {
        mana::merge(cells, w);
    }
}

/// Subtracts every guaranteed constant `ADD_MANA` of `ab` from `cells`. Returns
/// `false` if any cell is saturated (`0xffff`), all cells are full, or a
/// matching cell lacks the subtracted units (callers fall back to a fresh
/// potential walk).
fn unmerge_all(cells: &mut [u32; unit::CELLS], ab: &Ability<'_>) -> bool {
    if cells.iter().any(|&c| unit::count(c) == 0xffff) || cells.iter().all(|&c| unit::count(c) > 0)
    {
        return false;
    }
    let mut next = *cells;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts) {
            ManaOp::Add(w) => {
                if !unmerge_units(&mut next, unit::key_of(w), ((w >> 16) & 0xff) as u16) {
                    return if has_branch(ab.effect.ops) {
                        unmerge_branched(cells, ab)
                    } else {
                        false
                    };
                }
            }
            ManaOp::Branch => return unmerge_branched(cells, ab),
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
    /// True if any flexible source overflowed `mana::FLEX` distinct buckets or
    /// a bucket's `u8::MAX` count (or was approximated as multi-unit), forcing
    /// `without_slot` to fall back to `potential_into_without`.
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
    ) {
        self.full.cells = mana::pool(cx.g, seat);
        self.full.flex.len = 0;
        self.full.multi.len = 0;
        self.fixed_sac_len = 0;
        self.contributed = [0; super::SLOT_WORDS];
        self.flex_contributed = [0; super::SLOT_WORDS];
        self.overflowed = false;
        let skip = bar.reserved();
        let lost = bar.lost.as_ref();
        let has_flex = cx.env.derive.prog.has_flex_mana();
        each(cx, seat, true, |cx, slot| {
            if skip == Some(slot) {
                return true;
            }
            if !has_flex {
                let prog = cx.env.derive.prog;
                let mut want = mana_mask(cx, slot);
                while want != 0 {
                    let i = want.trailing_zeros() as u8;
                    want &= want - 1;
                    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                        break;
                    };
                    if !free(&ab) || lost_ab(lost, slot, &ab) || !ready(cx, seat, slot, &ab, true) {
                        continue;
                    }
                    if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                        self.mark_contributed(slot);
                        merge_all(&mut self.full.cells, &ab);
                    } else {
                        self.add_source(cx, seat, slot, lost);
                    }
                    break;
                }
                return true;
            }
            self.add_source(cx, seat, slot, lost);
            true
        });
    }

    fn add_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        lost: Option<&[u32; super::SLOT_WORDS]>,
    ) {
        let before_approx = cx.env.mana_approx;
        let kind = source_tracked(cx, seat, slot, lost, &mut self.full);
        if cx.env.mana_approx > before_approx {
            self.overflowed = true;
        }
        match kind {
            SourceKind::None => {}
            SourceKind::Flex => {
                self.mark_contributed(slot);
                self.mark_flex(slot);
            }
            SourceKind::Fixed { ab_idx, single_sac } => {
                self.mark_contributed(slot);
                if single_sac {
                    self.record_fixed_sac(slot, ab_idx);
                }
            }
        }
    }

    /// Returns the supply with `slot` removed in O(1) when exact, else `None`
    /// (caller falls back to [`potential_into_without`]).
    pub(super) fn without_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        lost: Option<&[u32; super::SLOT_WORDS]>,
    ) -> Option<Supply> {
        if !self.has_contributed(slot) {
            return Some(self.full);
        }
        if self.overflowed {
            return None;
        }
        if self.is_flex(slot) {
            let (key, mask) = flex_unit_of(cx, seat, slot, lost)?;
            let mut s = self.full;
            return s.flex.remove_one(key, mask).then_some(s);
        }
        let f_len = usize::from(self.fixed_sac_len);
        let ab_idx = self
            .fixed_sac
            .get(..f_len)
            .and_then(|s| s.iter().find(|&&(u, _)| u == slot))
            .map(|&(_, i)| i)?;
        let prog = cx.env.derive.prog;
        let ab = ability_of(cx.g, &*cx.d, prog, slot, ab_idx)?;
        let mut s = self.full;
        unmerge_all(&mut s.cells, &ab).then_some(s)
    }
}

/// The one unit `ab` guarantees, when it adds exactly one unit of one type.
pub(crate) fn one_unit(ab: &Ability<'_>) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
        match classify_op(op, ab.effect.consts) {
            ManaOp::Add(w) => {
                let k = unit::key_of(w);
                if out.is_some() || (w >> 16) & 0xff != 1 || usize::from(unit::ty(k)) >= unit::TYPES
                {
                    return if has_branch(ab.effect.ops) {
                        one_unit_branched(ab)
                    } else {
                        None
                    };
                }
                out = Some(k);
            }
            ManaOp::Branch => return one_unit_branched(ab),
            ManaOp::Other => {}
        }
    }
    out
}

/// `seat`'s pool plus what its untapped mana sources could add now (CR
/// 601.2g, 605.3a). Each source's mana abilities with no cost but `{T}`
/// are read in index order. One such ability: its constant `ADD_MANA`
/// amounts are fixed units. Two or more, each adding one unit of the same
/// class and attributes: one flexible unit whose mask holds their types,
/// bucketed by `(key, mask)` in `s.flex` (106.1, the choice of a colour is
/// the choice of an ability). Anything else, or a source past [`mana::FLEX`]
/// distinct buckets (or past 255 in one bucket): the first ability only,
/// counted in `env.mana_approx` (its mana is truly there, so no listed cast
/// is unpayable). With `Program::has_flex_mana` false every source has at
/// most one such ability, and the scan stops at the first as it always
/// did: no mask, no extra ability read. A source whose first ready
/// ability has a self-sacrifice leg is read as with flexible sources even
/// then (the flag counts only cost-free abilities, so it can be false
/// while a sacrificing source has one ability per colour).
pub fn potential<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Supply {
    let mut s = Supply::of([0; unit::CELLS]);
    potential_into(cx, seat, &mut s);
    s
}

/// [`potential`] written into `s` in place (a listing keeps one, so the
/// supply is never copied).
pub fn potential_into<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
) {
    potential_into_except(cx, seat, None, s);
}

/// Fast cells-only potential for programs without flexible mana sources: fills
/// `cells` without zeroing a [`Supply`], returning `false` if the program has
/// flexible sources or a ready legged mana source is encountered (in which
/// case the caller falls back to [`potential_into`]).
pub(crate) fn potential_cells_only<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; unit::CELLS],
) -> bool {
    if cx.env.derive.prog.has_flex_mana() {
        return false;
    }
    *cells = mana::pool(cx.g, seat);
    let mut ok = true;
    each(cx, seat, true, |cx, slot| {
        let prog = cx.env.derive.prog;
        let mut want = mana_mask(cx, slot);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if !free(&ab) || !ready(cx, seat, slot, &ab, true) {
                continue;
            }
            if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                merge_all(cells, &ab);
                break;
            }
            ok = false;
            return false;
        }
        true
    });
    ok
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
    potential_into_without(cx, seat, ([bar.reserved(), None], bar.lost.as_ref()), s);
}

/// [`potential_into`], leaving out the two slots in `skip` (a source that is
/// about to be sacrificed and an activation's reserved `{T}` source) and
/// the sacrifice abilities of every slot of the set `lost`.
pub fn potential_into_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): ([Option<u16>; 2], Option<&[u32; super::SLOT_WORDS]>),
    s: &mut Supply,
) {
    s.cells = mana::pool(cx.g, seat);
    s.flex.len = 0;
    s.multi.len = 0;
    if !cx.env.derive.prog.has_flex_mana() {
        // `ready` refuses a slot `seat` does not control on the
        // battlefield, so only the mana sources are asked for their
        // abilities, in slot order.
        each(cx, seat, true, |cx, slot| {
            if skip.contains(&Some(slot)) {
                return true;
            }
            let prog = cx.env.derive.prog;
            let mut want = mana_mask(cx, slot);
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                    break;
                };
                if !free(&ab) || lost_ab(lost, slot, &ab) || !ready(cx, seat, slot, &ab, true) {
                    continue;
                }
                if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                    merge_all(&mut s.cells, &ab);
                } else {
                    // A sacrifice/restriction leg on this source: the flag may
                    // not count it, so read all alternatives, never just first.
                    source(cx, seat, slot, lost, s);
                }
                break;
            }
            true
        });
        return;
    }
    each(cx, seat, true, |cx, slot| {
        if !skip.contains(&Some(slot)) {
            source(cx, seat, slot, lost, s);
        }
        true
    });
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

/// The card and face whose abilities the permanent in `slot` has (as
/// [`super::ability_of`] reads them), read once per source.
fn face_of<G: GameStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<(u16, u8)> {
    let s = g.regions().slots.get(slot as usize).copied()?;
    let v = d.view();
    chars::ability_face(prog, chars::copies(v.ce_orders), &s, v.chars, slot.into())
}

/// A source's alternatives so far: their type mask, the class and
/// attributes they all share, and whether each adds one unit of them.
struct Alts {
    mask: u8,
    rest: Option<u16>,
    units: bool,
}

impl Alts {
    fn note(&mut self, ab: &Ability<'_>) {
        match one_unit(ab) {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                self.mask |= 1 << unit::ty(k);
            }
            _ => self.units = false,
        }
    }
}

/// Whether ability `ab` of `slot` is one the set `lost` bars: a sacrifice of
/// a source a chosen cost leg needs (its other abilities still count).
fn lost_ab(lost: Option<&[u32; super::SLOT_WORDS]>, slot: u16, ab: &Ability<'_>) -> bool {
    lost.is_some_and(|l| {
        l.get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }) && super::costs::sacrifices_self(ab)
}

/// One source's share of [`potential`] when the program has flexible
/// sources. The face is read once; `ready` runs once per `{T}` shape for the
/// abilities with no target and instant timing (the answer then depends on
/// the `{T}` part alone). A sorcery-timed or targeted one is asked on its
/// own and leaves the cache as it was.
fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; super::SLOT_WORDS]>,
    s: &mut Supply,
) {
    let _ = source_tracked(cx, seat, slot, lost, s);
}

/// What `source_tracked` contributed to the supply for one slot.
enum SourceKind {
    None,
    Flex,
    Fixed { ab_idx: u8, single_sac: bool },
}

/// Scans `slot`'s ready cost-free mana abilities, returning the first ready
/// ability, its index, the count of ready cost-free abilities, and the
/// single-unit alternatives accumulator.
fn scan_source<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; super::SLOT_WORDS]>,
) -> Option<(Ability<'e>, u8, u8, Alts)> {
    let prog = cx.env.derive.prog;
    let (card, face) = face_of(cx.g, &*cx.d, prog, slot)?;
    let (mut first, mut first_idx, mut n) = (None, 0u8, 0u8);
    let want = mana_mask(cx, slot);
    let mut alt = Alts {
        mask: 0,
        rest: None,
        units: true,
    };
    // `ready` by `{T}` part: untapped-only and not.
    let mut ok: [Option<bool>; 2] = [None; 2];
    for i in 0..MAX_ABILITIES {
        if want & (1 << i) == 0 {
            continue;
        }
        let Some(ab) = prog.ability(card, face, i) else {
            break;
        };
        if !free(&ab) || !ab.mana || lost_ab(lost, slot, &ab) {
            continue;
        }
        let k = usize::from(ab.tap);
        // The cache holds the answer for an instant-speed, targetless
        // ability only; any other ability neither reads nor writes it.
        // An identity ability's answer is its own (CR 903.4), and a
        // restriction reads the board, so it is asked on its own too
        // (CR 602.5: a restricted mana ability is still a mana ability).
        let plain = ab.effect.targets.is_empty()
            && ab.effect.timing == gx_prog::spell::Timing::Instant
            && ab.identity == 0
            && !ab
                .costs
                .iter()
                .any(|l| l.kind == gx_prog::spell::leg::REQUIRES_CONTROL);
        let r = match ok.get(k).copied().flatten().filter(|_| plain) {
            Some(r) => r,
            None => {
                let r = ready(cx, seat, slot, &ab, true);
                if let (true, Some(o)) = (plain, ok.get_mut(k)) {
                    *o = Some(r);
                }
                r
            }
        };
        if !r {
            continue;
        }
        n += 1;
        // A source's units are read only once it has a second ability, so
        // a one-ability source costs what it did before (no decode).
        match (n, first) {
            (1, _) => {
                first = Some(ab);
                first_idx = i;
            }
            (2, Some(f)) => {
                alt.note(&f);
                alt.note(&ab);
            }
            _ => alt.note(&ab),
        }
    }
    Some((first?, first_idx, n, alt))
}

/// The `(key, mask)` flexible unit `slot` produces when it qualifies for
/// `Flex`, or `None` otherwise (shared with [`source_tracked`] so
/// [`SlotPot::without_slot`] decrements the exact bucket `add_source` bumped).
fn flex_unit_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; super::SLOT_WORDS]>,
) -> Option<(u16, u8)> {
    let (_, _, n, alt) = scan_source(cx, seat, slot, lost)?;
    let same = alt.units && alt.mask.count_ones() == 1;
    (n >= 2 && !same && alt.units).then(|| (alt.rest.unwrap_or(0), alt.mask))
}

/// Like [`source`], returning what `slot` contributed to `s`.
fn source_tracked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&[u32; super::SLOT_WORDS]>,
    s: &mut Supply,
) -> SourceKind {
    let Some((ab, first_idx, n, alt)) = scan_source(cx, seat, slot, lost) else {
        return SourceKind::None;
    };
    // Every alternative the same one unit: the first is exact.
    let same = alt.units && alt.mask.count_ones() == 1;
    if n >= 2 && !same {
        if alt.units && s.flex.push_counted(alt.rest.unwrap_or(0), alt.mask) {
            return SourceKind::Flex;
        }
        cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
    }
    merge_all(&mut s.cells, &ab);
    SourceKind::Fixed {
        ab_idx: first_idx,
        single_sac: n == 1 && super::costs::sacrifices_self(&ab),
    }
}
