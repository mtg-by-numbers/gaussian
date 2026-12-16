//! `gx-core::control::activate::potential::slot`: single-slot admitted constant
//! mana contribution for dual-use tap-pay + mana permanents (CR 702.51a,
//! 702.126a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::alts::{Alts, GroupedAlts};
use super::branch::unmerge_units;
use super::energy::spend;
use super::legs::{self, Budget};
use super::{Ctx, GameStore, StepError, chosen_ty, mana_mask, merge_all};
use crate::control::activate::bar::{self, Lost};
use crate::control::activate::{costs, plain, try_ready};
use crate::mana::{self, ALTS, Supply};

/// Total life cost of `ab`'s fixed `leg::LIFE` legs (0 when none).
#[inline]
pub(crate) fn life_cost(ab: &Ability<'_>) -> u32 {
    ab.costs
        .iter()
        .filter(|l| l.kind == gx_prog::spell::leg::LIFE)
        .fold(0u32, |acc, l| acc.saturating_add(u32::from(l.n)))
}

/// Remaining life a walk may commit to `leg::LIFE` mana abilities (CR 119.4,
/// 118.3, 119.8), initialized lazily on the first life-cost ability seen.
#[derive(Clone, Copy)]
pub(super) struct LifeBudget {
    spent: u32,
    init: Option<(u32, u32)>,
    pub(super) touched: bool,
}

impl LifeBudget {
    #[inline]
    pub(super) const fn new(spent: u32) -> Self {
        Self {
            spent,
            init: None,
            touched: false,
        }
    }

    #[inline]
    pub(super) fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        cost: u32,
    ) -> bool {
        if cost == 0 {
            return true;
        }
        self.touched = true;
        let (initial, rem) = *self.init.get_or_insert_with(|| {
            let have =
                cx.g.regions()
                    .seats
                    .get(seat as usize)
                    .map_or(0, |s| s.life);
            let r = u32::try_from(have).unwrap_or(0).saturating_sub(self.spent);
            let a = if r > 0 && !crate::control::pay::can_pay_life(cx, seat, 1) {
                0
            } else {
                r
            };
            (a, a)
        });
        if cost <= rem {
            return true;
        }
        if cost <= initial {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
        false
    }

    #[inline]
    pub(super) fn charge(&mut self, cost: u32) {
        if let Some((_, rem)) = self.init.as_mut().filter(|_| cost > 0) {
            *rem = rem.saturating_sub(cost);
        }
    }

    #[inline]
    pub(super) fn rem(&self) -> u32 {
        self.init.map_or(0, |(_, r)| r)
    }
}

/// The card and face whose abilities the permanent in `slot` has (as
/// `activate::ability_of` reads them), read once per source.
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

/// Whether ability `ab` of `slot` is one the set `lost` bars: a sacrifice of
/// a source a chosen cost leg needs, or a `{T}` of one a tap leg needs (its
/// other abilities still count).
pub(super) fn lost_ab(lost: Option<&Lost>, slot: u16, ab: &Ability<'_>) -> bool {
    lost.is_some_and(|l| bar::lost_bars(l, slot, ab))
}

/// One source's share of `potential` when the program has flexible
/// sources. The face is read once; `ready` runs once per `{T}` shape for the
/// abilities with no target and instant timing (the answer then depends on
/// the `{T}` part alone). A sorcery-timed or targeted one is asked on its
/// own and leaves the cache as it was.
pub(super) fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let _ = source_tracked_with_want(cx, (seat, slot), (None, None), lost, budget, s, None)?;
    Ok(())
}

/// [`source`] with the caller's precomputed `mana_mask` (`want`).
pub(super) fn source_with_want<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    want: u64,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    source_with_want_memo(cx, (seat, slot), (want, None), lost, budget, s, None)
}

/// [`source_with_want`], reusing a precomputed face and populating `memo` on miss.
pub(super) fn source_with_want_memo<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (want, pre_at): (u64, Option<(u16, u8)>),
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
    memo: Option<&mut plain::Memo>,
) -> Result<(), StepError> {
    let _ = source_tracked_with_want(
        cx,
        (seat, slot),
        (Some(want), pre_at),
        lost,
        budget,
        s,
        memo,
    )?;
    Ok(())
}

/// What `source_tracked` contributed to the supply for one slot.
pub(super) enum SourceKind {
    None,
    Flex,
    Multi,
    Fixed { ab_idx: u8, single_sac: bool },
}

pub(super) type Scanned<'e> = (Ability<'e>, u8, u8, Alts, Option<u16>);
type ScanOut<'e> = (Option<Scanned<'e>>, u64, Option<(u16, u8)>);

/// Scans `slot`'s ready cost-free mana abilities, separating tap/non-pool
/// abilities from repeatable `!tap` pool-legged abilities (`pool_mask`).
pub(super) fn scan_source<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    slot: u16,
    want: Option<u64>,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
) -> Result<ScanOut<'e>, StepError> {
    scan_source_memo(cx, seat, slot, (want, None), lost, budget, None)
}

#[inline]
fn cached_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    plain: bool,
    ok: &mut [Option<bool>; 2],
) -> Result<bool, StepError> {
    let k = usize::from(ab.tap);
    if plain && let Some(r) = ok.get(k).copied().flatten() {
        return Ok(r);
    }
    let r = try_ready(cx, seat, slot, ab, true)?;
    if let (true, Some(o)) = (plain, ok.get_mut(k)) {
        *o = Some(r);
    }
    Ok(r)
}

fn scan_source_memo<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    seat: u8,
    slot: u16,
    (want, pre_at): (Option<u64>, Option<(u16, u8)>),
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    memo: Option<&mut plain::Memo>,
) -> Result<ScanOut<'e>, StepError> {
    let prog = cx.env.derive.prog;
    // A face-down permanent has no face, only granted abilities (CR 708.2a).
    let at = match pre_at {
        Some(f) => Some(f),
        None => face_of(cx.g, &*cx.d, prog, slot),
    };
    let (mut first, mut first_idx, mut n) = (None, 0u8, 0u8);
    let (mut max_spend, mut has_self_sac) = ((0u32, 0u32), false);
    let (mut pool_mask, mut tap_pool) = (0u64, 0u64);
    // CR 607.2, 106.1: lazily read the colour the source chose at most once.
    let (mut chosen, mut alt, mut ok, mut saw) = (None, Alts::new(), [None; 2], 0u8);
    let orig_want = want.map_or_else(|| mana_mask(cx, slot), Ok)?;
    let mut want = orig_want;
    let mut track = super::cells::MultiTrack::new(memo.is_some(), at, orig_want);
    let mut past = plain::Past::new();
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        // CR 605.1a: a granted mana ability is one too, past the printed.
        let Some((ab, own)) = past.ability_in_own(&*cx.d, prog, at, (slot, i, want != 0)) else {
            track.drop_out();
            break;
        };
        if !ab.mana || lost_ab(lost, slot, &ab) || !super::coupled::free_or_mark(&ab, &mut saw) {
            track.drop_out();
            continue;
        }
        if !ab.tap && legs::has_pool_or_ctr(&ab) {
            track.drop_out();
            pool_mask |= 1u64 << i;
            continue;
        }
        let pooled = legs::has_pool_leg(&ab);
        let (self_sac, sp) = (costs::sacrifices_self(&ab), spend(&ab));
        // The cache holds the answer for an instant-speed, targetless
        // ability only; any other ability neither reads nor writes it.
        // An identity ability's answer is its own (CR 903.4), a life cost
        // reads life/replacements (CR 119.4, 119.8), and a restriction reads
        // the board, so each is asked on its own too (CR 602.5).
        let plain = sp == (0, 0)
            && !pooled
            && ab.effect.targets.is_empty()
            && ab.effect.timing == gx_prog::spell::Timing::Instant
            && ab.identity == 0
            && !legs::uncacheable_leg(&ab);
        let r = cached_ready(cx, (seat, slot), &ab, plain, &mut ok)?;
        if !r || !budget.tap_fits(cx, (seat, slot), (&ab, sp, pooled, self_sac), lost)? {
            track.drop_out();
            continue;
        }
        track.step(prog, &ab, own && plain);
        tap_pool |= u64::from(pooled) << i;
        has_self_sac |= self_sac;
        max_spend = (max_spend.0.max(sp.0), max_spend.1.max(sp.1));
        n += 1;
        // A source's units are read only once it has a second ability, so
        // a one-ability source costs what it did before (no decode).
        if n == 1 {
            (first, first_idx) = (Some(ab), i);
        } else {
            let src = (
                *chosen.get_or_insert_with(|| chosen_ty(cx, slot)),
                mana::slot_is_snow(&*cx.d, slot),
            );
            if let (2, Some(f)) = (n, first) {
                alt.note(cx, seat, Some(slot), &f, src);
            }
            alt.note(cx, seat, Some(slot), &ab, src);
        }
    }
    track.finish(memo);
    if first.is_some() {
        budget.finish_source(
            cx,
            (seat, slot, at),
            (max_spend, has_self_sac, tap_pool),
            lost,
        )?;
    }
    super::coupled::note(cx, slot, saw);
    Ok((first.map(|f| (f, first_idx, n, alt, chosen)), pool_mask, at))
}

/// Pushes a source with an each-unit ability and others as one `Multi` source
/// of the alternatives `alt` reads (CR 106.1, 605.3a); `false`, nothing pushed,
/// when it reads none or `s.multi` has no room.
fn each_pushed(alt: &Alts, s: &mut Supply) -> bool {
    let Some(g) = alt.each_alts() else {
        return false;
    };
    match (
        g.keys.get(..g.len),
        g.amts.get(..g.len),
        g.masks.get(..g.len),
    ) {
        (Some(k), Some(a), Some(mk)) => s.multi.push_with(k, a, mk),
        _ => false,
    }
}

/// [`SlotMana::Multi`] of an unfixed shape when some alternative of `g` is
/// admitted under `admit`, else [`SlotMana::None`].
fn other_if_admitted(g: &GroupedAlts, admit: u128) -> SlotMana {
    let admitted = g
        .keys
        .get(..g.len)
        .is_some_and(|ks| ks.iter().any(|&k| mana::admits(admit, k)));
    if admitted {
        SlotMana::Multi(MultiShape::Other)
    } else {
        SlotMana::None
    }
}

/// Pushes one source whose one-unit abilities fall in `nb` restriction classes
/// as one `Multi` source: it adds one unit under one of the classes `bk`, any
/// of that class's types (CR 605.3a, 106.1, 106.6). `false`, nothing pushed,
/// past [`ALTS`] classes or when `s.multi` has no room.
fn multi_buckets(m: &mut mana::Multi, bk: &[(u16, u8); unit::TYPES], nb: usize) -> bool {
    let (mut keys, mut masks, ones) = ([0u16; ALTS], [0u8; ALTS], [1u8; ALTS]);
    let Some(used) = bk.get(..nb).filter(|u| u.len() <= ALTS) else {
        return false;
    };
    for ((k, mk), &(key, mask)) in keys.iter_mut().zip(&mut masks).zip(used) {
        (*k, *mk) = (key, mask);
    }
    match (keys.get(..nb), masks.get(..nb), ones.get(..nb)) {
        (Some(k), Some(mk), Some(a)) => m.push_with(k, a, mk),
        _ => false,
    }
}

/// The `(key, mask)` flexible unit `slot` produces when it qualifies for
/// `Flex`, or `Ok(None)` otherwise (shared with [`source_tracked`] so
/// `SlotPot::without_slot` decrements the exact bucket `add_source` bumped).
pub(super) fn flex_unit_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&Lost>,
) -> Result<Option<(u16, u8)>, StepError> {
    let mut budget = Budget::new(0);
    let Some((_, _, n, alt, _)) = scan_source(cx, seat, slot, None, lost, &mut budget)?.0 else {
        return Ok(None);
    };
    let mut bk = [(0u16, 0u8); unit::TYPES];
    // A source whose abilities share one key is one unit (its mask holds every
    // type); one admitted under two classes is several, which `SlotPot`
    // rebuilds instead of removing.
    Ok((n >= 2 && alt.mask.count_ones() > 1 && alt.buckets(&mut bk) == 1).then(|| bk[0]))
}

/// Like [`source`], returning what `slot` contributed to `s`.
pub(super) fn source_tracked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<SourceKind, StepError> {
    source_tracked_with_want(cx, (seat, slot), (None, None), lost, budget, s, None)
}

fn source_tracked_with_want<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    want_at: (Option<u64>, Option<(u16, u8)>),
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
    memo: Option<&mut plain::Memo>,
) -> Result<SourceKind, StepError> {
    let (scanned, pool_mask, at) = scan_source_memo(cx, seat, slot, want_at, lost, budget, memo)?;
    let pool_hit =
        pool_mask != 0 && legs::emit_pools(cx, (seat, slot, at), (pool_mask, lost), budget, s)?;
    let Some((ab, first_idx, n, alt, chosen)) = scanned else {
        return Ok(if pool_hit {
            SourceKind::Multi
        } else {
            SourceKind::None
        });
    };
    // CR 106.1, 605.3a: one ability of several units, each of any colour, is
    // that many flexible units; the slot is recomputed, never removed in O(1).
    if n == 1
        && let Some(e) = super::each::shape(&ab, mana::slot_is_snow(&*cx.d, slot))
    {
        let units = [(e.key, e.mask); 8];
        let ok = units
            .get(..usize::from(e.n))
            .is_some_and(|u| s.flex.push_buckets(u));
        if ok {
            return Ok(SourceKind::Multi);
        }
        cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
    }
    if n >= 2 {
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let nb = alt.buckets(&mut bk);
        // Every alternative the same one unit: the first is exact.
        let same = nb == 1 && alt.mask.count_ones() == 1;
        if !same {
            // CR 106.1, 605.3a: an each-unit ability beside others is one
            // alternative of the source's one tap, each unit flexible.
            if each_pushed(&alt, s) {
                return Ok(SourceKind::Multi);
            }
            // Single restriction key, all one-unit: cheapest exact bucket (`I444b`).
            if nb == 1 {
                if let Some(units) = bk.get(..1)
                    && s.flex.push_buckets(units)
                {
                    return Ok(SourceKind::Flex);
                }
            } else if let Some((keys, amts)) = alt.multi_alts() {
                if let (&[k], &[a]) = (keys, amts) {
                    // All alternatives share one key: the largest amount dominates.
                    mana::merge(&mut s.cells, unit::word(k, a));
                    return Ok(SourceKind::Fixed {
                        ab_idx: first_idx,
                        single_sac: false,
                    });
                }
                if s.multi.push(keys, amts) {
                    return Ok(SourceKind::Multi);
                }
            } else if let Some(g) = alt.grouped_alts() {
                // CR 106.1, 605.3a: past `ALTS` distinct keys, grouped by
                // `(rest, amt)` into fixed, flexible and `ONE_TYPE` slots.
                if let (Some(k), Some(a), Some(mk)) = (
                    g.keys.get(..g.len),
                    g.amts.get(..g.len),
                    g.masks.get(..g.len),
                ) && s.multi.push_with(k, a, mk)
                {
                    return Ok(SourceKind::Multi);
                }
            } else if nb > 1 {
                // The abilities of one source share its one `{T}` (CR 605.3a):
                // one unit under one class, never one per class (CR 106.6).
                if gx_state::mutant::on("one-tap-counts-each-class") {
                    if let Some(units) = bk.get(..nb)
                        && s.flex.push_buckets(units)
                    {
                        return Ok(SourceKind::Flex);
                    }
                } else if multi_buckets(&mut s.multi, &bk, nb) {
                    return Ok(SourceKind::Multi);
                }
            }
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    let chosen = chosen.unwrap_or_else(|| chosen_ty(cx, slot));
    let snow = mana::slot_is_snow(&*cx.d, slot);
    merge_all(cx, &mut s.cells, &ab, seat, Some(slot), (chosen, snow));
    Ok(SourceKind::Fixed {
        ab_idx: first_idx,
        single_sac: n == 1 && costs::sacrifices_self(&ab),
    })
}

/// Emits one activation of a `!tap` pool-legged mana ability group into `s`.
pub(super) fn emit_pool_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (ab, n, alt, chosen): (&Ability<'_>, u8, &Alts, Option<u16>),
    s: &mut Supply,
) {
    let mut bk = [(0u16, 0u8); unit::TYPES];
    if n >= 2 {
        let nb = alt.buckets(&mut bk);
        if !(nb == 1 && alt.mask.count_ones() == 1) {
            let ok = if nb == 1 {
                bk.get(..1).is_some_and(|u| s.flex.push_buckets(u))
            } else if let Some((keys, amts)) = alt.multi_alts() {
                if let (&[k], &[a]) = (keys, amts) {
                    mana::merge(&mut s.cells, unit::word(k, a));
                    true
                } else {
                    s.multi.push(keys, amts)
                }
            } else if let Some(g) = alt.grouped_alts() {
                let sl = (
                    g.keys.get(..g.len),
                    g.amts.get(..g.len),
                    g.masks.get(..g.len),
                );
                matches!(sl, (Some(k), Some(a), Some(mk)) if s.multi.push_with(k, a, mk))
            } else {
                nb > 1 && multi_buckets(&mut s.multi, &bk, nb)
            };
            if ok {
                return;
            }
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
    }
    let ch = chosen.unwrap_or_else(|| chosen_ty(cx, slot));
    let snow = mana::slot_is_snow(&*cx.d, slot);
    merge_all(cx, &mut s.cells, ab, seat, Some(slot), (ch, snow));
}

/// What admitted constant mana `slot` contributed to `potential_into` under
/// `admit`, so tap-pay affordability (`convoke::units_slow`) can skip, merge,
/// or add tap-pay units without double-counting (CR 702.51a, 702.126a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotMana {
    /// Zero admitted free mana units (tap-pay may add freely).
    None,
    /// One admitted fixed unit of `key` merged into `supply.cells`.
    SingleFixed { key: u16 },
    /// One admitted flexible unit `(key, mask)` pushed into `supply.flex`.
    SingleFlex { key: u16, mask: u8 },
    /// Two or more admitted units (leave mana contribution intact), with the
    /// shape `supply` holds them in.
    Multi(MultiShape),
}

/// How a [`SlotMana::Multi`] source sits in the supply, so tap-pay can take
/// exactly it out and offer its mana or its tap-pay unit (CR 702.51a, 601.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MultiShape {
    /// One admitted key, `amount >= 2`, merged into `supply.cells`.
    Cells { key: u16, amount: u8 },
    /// The source's `Multi` bucket alternatives (`alt.multi_alts()`).
    Alts {
        keys: [u16; ALTS],
        amts: [u8; ALTS],
        n: u8,
    },
    /// Several keys at once, or several flexible units.
    Other,
}

impl MultiShape {
    /// The source's mana alternatives `(keys, amts, n)`; `None` for
    /// [`Other`](Self::Other), which tap-pay leaves as mana only.
    pub(crate) fn alts(&self) -> Option<([u16; ALTS], [u8; ALTS], usize)> {
        match *self {
            Self::Cells { key, amount } => Some(([key, 0, 0, 0], [amount, 0, 0, 0], 1)),
            Self::Alts { keys, amts, n } => Some((keys, amts, usize::from(n))),
            Self::Other => None,
        }
    }

    /// Takes this source's mana out of `supply`; `false` (and `supply` in an
    /// unspecified state: callers work on a copy) when it is not all there.
    pub(crate) fn take_out(&self, supply: &mut Supply) -> bool {
        match *self {
            Self::Cells { key, amount } => {
                (0..amount).all(|_| unmerge_unit(&mut supply.cells, key))
            }
            Self::Alts { keys, amts, n } => {
                let (n, zeros) = (usize::from(n), [0u8; ALTS]);
                match (keys.get(..n), amts.get(..n), zeros.get(..n)) {
                    (Some(k), Some(a), Some(m)) => supply.multi.remove_one(k, a, m),
                    _ => false,
                }
            }
            Self::Other => false,
        }
    }
}

/// Evaluates `slot`'s admitted constant mana contribution under `admit`,
/// matching `source_tracked` so callers can replace a single narrower unit
/// with a merged flexible unit without double-counting.
pub(crate) fn slot_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    admit: u128,
) -> Result<SlotMana, StepError> {
    let want = mana_mask(cx, slot)?;
    if want == 0 {
        return Ok(SlotMana::None);
    }
    let mut budget = Budget::new(0);
    let (scanned, pool_mask, at) = scan_source(cx, seat, slot, Some(want), None, &mut budget)?;
    let mut tmp = Supply::of([0; unit::CELLS]);
    if pool_mask != 0
        && legs::emit_pools(
            cx,
            (seat, slot, at),
            (pool_mask, None),
            &mut budget,
            &mut tmp,
        )?
    {
        return Ok(SlotMana::Multi(MultiShape::Other));
    }
    let Some((ab, _, n, alt, _)) = scanned else {
        return Ok(SlotMana::None);
    };
    if n >= 2 {
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let nb = alt.buckets(&mut bk);
        let same = nb == 1 && alt.mask.count_ones() == 1;
        if !same {
            // An each-unit source is no fixed shape tap-pay can take out.
            if let Some(g) = alt.each_alts() {
                return Ok(other_if_admitted(&g, admit));
            }
            if nb == 1 {
                return Ok(match bk.first().copied() {
                    Some(u) if mana::admits(admit, u.0) => SlotMana::SingleFlex {
                        key: u.0,
                        mask: u.1,
                    },
                    _ => SlotMana::None,
                });
            }
            if let Some((keys, amts)) = alt.multi_alts() {
                if !keys.iter().any(|&k| mana::admits(admit, k)) {
                    return Ok(SlotMana::None);
                }
                // One key is merged into the cells, as `source_tracked` does.
                if let (&[key], &[amount]) = (keys, amts) {
                    return Ok(SlotMana::Multi(MultiShape::Cells { key, amount }));
                }
                let (mut ks, mut am) = ([0u16; ALTS], [0u8; ALTS]);
                for (i, (&k, &a)) in keys.iter().zip(amts).enumerate() {
                    if let (Some(dk), Some(da)) = (ks.get_mut(i), am.get_mut(i)) {
                        *dk = k;
                        *da = a;
                    }
                }
                return Ok(SlotMana::Multi(MultiShape::Alts {
                    keys: ks,
                    amts: am,
                    n: keys.len() as u8,
                }));
            }
            // A grouped / one-type source is not a fixed shape tap-pay can take out.
            if let Some(g) = alt.grouped_alts() {
                return Ok(other_if_admitted(&g, admit));
            }
            if nb > 1 {
                return Ok(SlotMana::Multi(MultiShape::Other));
            }
        }
    }
    let mut cells = [0u32; unit::CELLS];
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    merge_all(cx, &mut cells, &ab, seat, Some(slot), src);
    let (mut total, mut single_key, mut keys) = (0u32, 0u16, 0u8);
    for &c in &cells {
        let cnt = u32::from(unit::count(c));
        let k = unit::key_of(c);
        if cnt != 0 && mana::admits(admit, k) {
            total = total.saturating_add(cnt);
            single_key = k;
            keys += 1;
        }
    }
    Ok(match total {
        0 => SlotMana::None,
        1 => SlotMana::SingleFixed { key: single_key },
        _ => SlotMana::Multi(match u8::try_from(total) {
            Ok(amount) if keys == 1 => MultiShape::Cells {
                key: single_key,
                amount,
            },
            _ => MultiShape::Other,
        }),
    })
}

/// Subtracts one unit of `key` from `cells`, returning `false` if absent.
pub(crate) fn unmerge_unit(cells: &mut [u32; unit::CELLS], key: u16) -> bool {
    unmerge_units(cells, key, 1)
}

/// Whether any remaining ability bit in `want` on `slot` is a free mana
/// ability carrying a leg (`SACRIFICE_SELF`, `REQUIRES_CONTROL`, or `LIFE`).
/// A walk asks it past a ready cost-free ability, so it also notes a coupled
/// ability it reads (`coupled::note`): the source's other `{T}` choice.
pub(super) fn has_legged_free<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mut want: u64,
) -> bool {
    let prog = cx.env.derive.prog;
    let at = face_of(cx.g, &*cx.d, prog, slot);
    let mut past = plain::Past::new();
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = past.get(&*cx.d, prog, at, (slot, i, want != 0)) else {
            break;
        };
        // Any legged free mana ability, or a layer-4 intrinsic basic-land mana
        // ability (which `Features::flex_mana` cannot see at build time),
        // requires the full flexible source path.
        if ab.mana
            && super::free(&ab)
            && (!ab.costs.is_empty()
                || gx_view::act_sets::basic_ability_by_routine(ab.effect.routine).is_some())
        {
            return true;
        }
        if super::coupled::shaped(&ab) {
            super::coupled::note(cx, slot, 1 << u8::from(!ab.tap));
        }
    }
    false
}
