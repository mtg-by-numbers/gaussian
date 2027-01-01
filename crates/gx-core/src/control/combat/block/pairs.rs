//! `gx-core::control::combat::block::pairs`: which blocker may block which
//! attacker row (CR 509.1, 509.1b-509.1d, 702.111b), the requirement solver
//! problem (CR 509.1c) and the unit lookups the `DeclareBlockers` frame
//! shares. Split out of `block` unchanged.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Flow"; D16.

use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::status;

use super::super::afford::{Blocks, can_afford_block};
use super::super::checks::{self, Active, Due, company};
use super::super::solver::BlockProblem;
use super::super::{SlotSet, Unit, kw, ty};
use super::evasion_points::{
    everything_point, fear_artifact_point, fear_point, flier_point, flies, horse_point,
    intimidate_colour_point, intimidate_fear_point, reach_point, shadow_point, sides,
};
use super::landwalk;
use crate::control::{Ctx, GameStore, StepError};
use gx_prog::spell::Pips;
use gx_view::derive::Buffer as _;

/// Defending seat's candidate blockers, controlled landwalk land predicates
/// (bits 0..=4 basic land types, bits 5..=11 non-basic variants; 0 when no
/// landwalk applies), and live Ring-bearers (CR 701.54a, 701.54c) for one
/// declaration check.
pub(crate) struct Blockers {
    pub(crate) seat: u8,
    pub(crate) slots: SlotSet,
    /// Creatures already blocking that may block one more (CR 509.1a, "can
    /// block an additional creature"); empty until [`Blockers::with_extra`].
    pub(crate) more: SlotSet,
    pub(super) lands: u16,
    pub(super) bearers: super::super::require::RingBearers,
}

/// Builds the CR 509.1c requirement solver problem and its current tax-free
/// maximum `M` for `seat`.
pub(crate) fn build_solver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mine: &Blockers,
    active: &Active,
) -> (BlockProblem, i32) {
    let mut prob = BlockProblem::empty();
    let mut b_units = [None; super::super::solver::MAX_SIDE];
    for slot in super::super::members(&mine.offered(), 0) {
        if let Some(u) = super::super::unit(cx, slot)
            && let Some(i) = prob.push_blocker(&u, active)
            && let Some(dst) = b_units.get_mut(i)
        {
            super::set_solver_cap(cx, &mut prob, i, &u, active);
            *dst = Some(u);
        }
    }
    let mut a_units = [None; super::super::solver::MAX_SIDE];
    for row in 0..super::super::n_rows(cx.g) {
        let Some(a) = attacker_unit(cx, row, seat) else {
            continue;
        };
        let counts = blocker_counts(cx, row);
        let min = active.min_blockers_of(cx, &a).min(u16::from(u8::MAX)) as u8;
        if let Some(j) = prob.push_attacker(row, &a, counts, min, active)
            && let Some(dst) = a_units.get_mut(j)
        {
            if active.has_max_blockers() {
                prob.set_attacker_cap(j, active.max_cap(cx, &a, counts.1));
            }
            *dst = Some(a);
        }
    }
    let mut blocks = active
        .has_block_costs()
        .then(|| Blocks::new(checks::declared_block_cost(cx, active, seat)));
    for (i, bu) in b_units.iter().enumerate() {
        let Some(b) = bu else {
            break;
        };
        for (j, au) in a_units.iter().enumerate() {
            let Some(a) = au else {
                break;
            };
            super::add_solver_edge(cx, &mut prob, (i, b), (j, a), mine, active, &mut blocks);
        }
    }
    for (j, a) in a_units.iter().map_while(Option::as_ref).enumerate() {
        active.kinds(cx, &mut prob, (j, a), &b_units);
    }
    if active.has_block_company() {
        set_company(cx, seat, &mut prob, mine, active);
    }
    let m = prob
        .max_reward_free(cx.env.nodes, cx.env.arcs, 0, None)
        .or_else(|| prob.max_reward(cx.env.nodes, cx.env.arcs, 0, None))
        .unwrap_or(0);
    (prob, m)
}

/// Tells `prob` who may block together (CR 509.1b): what the checks say of those who may still block
/// and of those `seat` has declared. A creature put onto the battlefield blocking is not declared
/// (CR 509.4), and another player's blockers are ignored (CR 802.4b).
#[cold]
#[inline(never)]
fn set_company<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    prob: &mut BlockProblem,
    mine: &Blockers,
    active: &Active,
) {
    let mut declared = company::NOBODY;
    for i in 0..super::super::n_rows(cx.g) {
        let Some(c) = super::super::row(cx.g, i).filter(|c| {
            c.flags & combat_flag::ENTERED == 0
                && c.flags & combat_role::MASK != combat_role::ATTACKER
        }) else {
            continue;
        };
        let slot = gx_state::store::ObjRef::from_u32(c.obj).slot;
        // Engine point (CR 802.4b): wrong, the blockers of every player are counted.
        let any = gx_state::mutant::on("company-of-every-player");
        if super::super::is(cx.g, &c, combat_role::BLOCKER)
            && super::super::unit(cx, usize::from(slot))
                .is_some_and(|u| u.controller == seat || any)
        {
            super::super::set_slot(&mut declared, slot);
        }
    }
    let who = company::with(&declared, &mine.offered());
    let co = active.company(cx, true, &who);
    prob.set_company(co, declared);
}

/// Whether the block of attacker `ai` by `bi`, which costs `cost`, may be completed with blockers
/// that have a cost themselves and can be paid beside it (CR 509.1b, 509.1d). `left` more may join.
#[cold]
#[inline(never)]
fn paid_company<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (prob, base_m): (&BlockProblem, i32),
    (bi, ai): (usize, usize),
    (mine, active): (&Blockers, &Active),
    (blocks, cost, left): (&mut Blocks, &Pips, u8),
) -> Result<bool, StepError> {
    for slot in super::super::members(&mine.offered(), 0) {
        let (Some(b), Some(i)) = (
            super::super::unit(cx, slot),
            prob.blocker_index(slot as u16),
        ) else {
            continue;
        };
        for row in (0..super::super::n_rows(cx.g)).filter(|_| i != bi) {
            let Some(j) = prob.attacker_index(row).filter(|&j| prob.is_taxed(i, j)) else {
                continue;
            };
            let Some(a) = attacker_unit(cx, row, mine.seat) else {
                continue;
            };
            let more = added_cost(cx, active, &b, &a).pips;
            if !can_afford_block(cx, mine.seat, blocks, (cost, &more))? {
                continue;
            }
            let mut with = prob.clone();
            with.set_edge(i, j, true, 0);
            if with.extendable(cx.env.nodes, cx.env.arcs, base_m, bi, ai) {
                return Ok(true);
            }
            let mut cost = *cost;
            checks::add_pips(&mut cost, &more);
            if left > 1
                && paid_company(
                    cx,
                    (&with, base_m),
                    (bi, ai),
                    (mine, active),
                    (blocks, &cost, left - 1),
                )?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether declaring `(u, row)` is affordable (including a second payable
/// blocker for an unblocked menace attacker, CR 509.1d, 702.111b) and meets
/// the CR 509.1c requirement maximum when `req` is `Some((prob, base_m))`.
pub(crate) fn pair_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    row: usize,
    mine: &Blockers,
    active: &Active,
    blocks: &mut Blocks,
    req: Option<(&BlockProblem, i32)>,
) -> Result<bool, StepError> {
    if active.has_block_costs() {
        let Some(a) = attacker_unit(cx, row, mine.seat) else {
            return Ok(false);
        };
        let cost = added_cost(cx, active, u, &a).pips;
        if !checks::is_zero(&cost) && super::refused_out(cx, mine.seat) {
            return Ok(false);
        }
        let min = usize::from(active.min_blockers_of(cx, &a));
        let need_others = min.saturating_sub(blockers_of(cx, row) + 1);
        if !can_afford_block(cx, mine.seat, blocks, (&[0; 8], &cost))?
            || (need_others > 0
                && !partners_affordable(
                    cx,
                    &a,
                    (row, u.obj.slot, need_others),
                    mine,
                    active,
                    (blocks, &cost),
                )?)
        {
            return Ok(false);
        }
    }
    if let Some((prob, base_m)) = req
        && (base_m > 0 || prob.has_company() || prob.asks_for_one())
    {
        let Some(bi) = prob.blocker_index(u.obj.slot) else {
            return Ok(false);
        };
        let Some(ai) = prob.attacker_index(row) else {
            return Ok(false);
        };
        if !prob.is_legal(bi, ai) {
            return Ok(false);
        }
        if !prob.extendable(cx.env.nodes, cx.env.arcs, base_m, bi, ai) {
            let asks = prob.has_company() && active.has_block_costs();
            if !asks || !super::super::attack::counts_paid(cx) {
                return Ok(false);
            }
            let Some(a) = attacker_unit(cx, row, mine.seat) else {
                return Ok(false);
            };
            let cost = added_cost(cx, active, u, &a).pips;
            return paid_company(
                cx,
                (prob, base_m),
                (bi, ai),
                (mine, active),
                (blocks, &cost, 2),
            );
        }
    }
    Ok(true)
}

/// What declaring that `b` blocks `a` adds to the cost of the blocks declared (CR 509.1d).
pub(super) fn added_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    b: &Unit,
    a: &Unit,
) -> Due {
    let n = super::super::n_pairs(cx.g);
    active.block_cost(cx, (b, a), n)
}

/// `need` other blockers in `mine` can block `a` on top of what `blocks` cost and `first` (CR
/// 509.1b, 509.1d).
#[cold]
pub(in crate::control::combat) fn partners_affordable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    (row, skip_slot, need): (usize, u16, usize),
    mine: &Blockers,
    active: &Active,
    (blocks, first): (&mut Blocks, &Pips),
) -> Result<bool, StepError> {
    let (mut best, keep) = ([([0u8; 8], u16::MAX); 16], need.min(16));
    let (mut found, mut extra) = (0usize, *first);
    for slot in super::super::members(&mine.offered(), 0) {
        let Some(b2) = other_partner(cx, a, (row, skip_slot), slot, mine, active) else {
            continue;
        };
        let cost = added_cost(cx, active, &b2, a).pips;
        // A partner that is offered no more can't join it either (`pair_allowed`).
        if !checks::is_zero(&cost) && super::refused_out(cx, mine.seat) {
            continue;
        }
        if need == 1 {
            if can_afford_block(cx, mine.seat, blocks, (first, &cost))? {
                return Ok(true);
            }
            continue;
        }
        keep_cheapest(&mut best, &mut extra, (keep, need, found), cost);
        found += 1;
    }
    if need == 1 || found < need {
        return Ok(false);
    }
    best.iter()
        .take(keep)
        .for_each(|&(p, _)| checks::add_pips(&mut extra, &p));
    can_afford_block(cx, mine.seat, blocks, (&[0; 8], &extra))
}

fn other_partner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    (row, skip_slot): (usize, u16),
    slot: usize,
    mine: &Blockers,
    active: &Active,
) -> Option<Unit> {
    if slot == usize::from(skip_slot) {
        return None;
    }
    let b = super::super::unit(cx, slot)?;
    let dup = b.status & status::BLOCKING != 0 && blocks_pair(cx, b.obj.to_u32(), row);
    (!dup && pair_may_block(cx, a, &b, mine, active)).then_some(b)
}

fn keep_cheapest(
    best: &mut [(Pips, u16)],
    extra: &mut Pips,
    (keep, need, found): (usize, usize, usize),
    cost: Pips,
) {
    let w: u16 = cost.iter().map(|&x| u16::from(x)).sum();
    if let Some(dst) = (found < keep).then(|| best.get_mut(found)).flatten() {
        *dst = (cost, w);
    } else if found < need {
        checks::add_pips(extra, &cost);
    } else if let Some(sl) = best.get_mut(..keep)
        && let Some((idx, &(_, max_w))) = sl.iter().enumerate().max_by_key(|(_, (_, mw))| *mw)
        && w < max_w
        && let Some(dst) = sl.get_mut(idx)
    {
        *dst = (cost, w);
    }
}

/// Whether `b` alone may block attacker `a`: the one predicate for a first
/// blocker and for the second blocker a menace attacker needs, so the two
/// cannot drift apart and leave a seat owing a blocker it cannot name
/// (CR 509.1, 509.1b, 613.11, 701.54c, 702.14c, 702.111b).
pub(crate) fn pair_may_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
    mine: &Blockers,
    active: &Active,
) -> bool {
    if !super::super::rule::blockable(cx, a, b, &mine.bearers, active) {
        return false;
    }
    // CR 609.4, 702.28b: a rule about shadow can also bar a blocker that has it, so it is asked first.
    let shadow = match active.has_despite() && a.any(kw::SHADOW) {
        true => active.shadow_block(cx, (a, b)),
        false => None,
    };
    let evasion = match shadow {
        None => evasion_allows(a, b),
        Some(may) => {
            let bare = |u: &Unit| Unit {
                kw: u.kw & !kw::SHADOW,
                ..*u
            };
            may && evasion_allows(&bare(a), &bare(b))
        }
    };
    if !evasion {
        return false;
    }
    if a.protection & gx_view::chars::PROTECTION_FILTERED != 0 && filter_protected(cx, a, b) {
        return false;
    }
    // 702.14c: `mine.lands` is 0 when no landwalk applies (no landwalk face, no attacker
    // of `seat` has it, or the defending seat controls no basic land type; 10 "Landwalk").
    let walks = a.any(kw::LANDWALK)
        && ((mine.lands != 0 && landwalk::landwalked(cx, a, mine.lands) && !walkers_cancel(b))
            || walk_always_point());
    // CR 609.4: asked only once landwalk bars the block.
    !walks || (active.has_despite() && walks_past(cx, (a, b), mine.lands, active))
}

/// Whether `b` may block `a` as though `a` had none of the landwalk the checks let `b` pass over
/// (CR 509.1b, 609.4, 702.14c): what is left of it finds no land.
#[cold]
#[inline(never)]
fn walks_past<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (a, b): (&Unit, &Unit),
    lands: u16,
    active: &Active,
) -> bool {
    let mut left = lands;
    active.passed_walks(cx, (a, b), |w| {
        left &= w.map_or(0, |w| !landwalk::lands_of(w));
    });
    !landwalk::landwalked(cx, a, left)
}

/// Engine point (CR 702.14c): wrong, a landwalker can't be blocked even when
/// the defending player controls no land of its type. Debug builds only.
#[cold]
fn walk_always_point() -> bool {
    gx_state::mutant::on("landwalk-always-unblockable")
}

/// Engine point (CR 702.14d): wrong, a blocker that has landwalk itself
/// cancels the attacker's landwalk. Debug builds only.
#[cold]
fn walkers_cancel(b: &Unit) -> bool {
    gx_state::mutant::on("landwalkers-cancel") && b.any(kw::LANDWALK)
}

/// CR 702.16f: whether attacker `a` has protection from blocker `b` by a
/// printed quality filter (a subtype, card type or mana value; CR 702.16a).
#[cold]
#[inline(never)]
pub(super) fn filter_protected<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
) -> bool {
    use gx_view::derive::Buffer as _;
    // Engine point (CR 702.16f): wrong, protection from a quality that is no
    // colour does not stop a block.
    if gx_state::mutant::on("protection-block-colour-only") {
        return false;
    }
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let (Some(ae), Some(be)) = (
        gx_view::chars::get(&v, usize::from(a.obj.slot)),
        gx_view::chars::get(&v, usize::from(b.obj.slot)),
    ) else {
        return false;
    };
    let mut fx = gx_prog::filter::FilterCx {
        controller: a.controller,
        source: a.obj.to_u32(),
        protector: crate::chosen::protector_of(cx.g.regions().slots, a.obj.to_u32()),
        ..Default::default()
    };
    // CR 607.2: the attacker's own entry choice, for a quality that asks.
    if a.protection & gx_view::chars::PROTECTION_CHOSEN != 0 {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    gx_view::chars::protected_from(
        prog,
        (v.chars_spill, cx.g.regions().patches),
        &ae,
        &be,
        b.obj.to_u32(),
        &fx,
    )
}

/// Whether `u` may block attacker row `row` now: the row attacks `seat`,
/// the evasion rules allow the pair, and a menace attacker not yet blocked
/// has a second possible blocker (702.111b; block-cost affordability of
/// that second blocker is checked in `pair_allowed`, 509.1d).
pub(super) fn can_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    row: usize,
    seat: u8,
    mine: &Blockers,
    active: &Active,
) -> bool {
    let Some(a) = attacker_unit(cx, row, seat) else {
        return false;
    };
    can_block_unit(cx, u, &a, row, mine, active)
}

/// Whether attacker `a` at `row` has room for another declared blocker (CR 509.1b).
pub(crate) fn has_room<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    row: usize,
    active: &Active,
) -> bool {
    let (total, declared) = blocker_counts(cx, row);
    let min = usize::from(active.min_blockers_of(cx, a));
    let need = if min > total {
        u16::try_from(min - total).unwrap_or(u16::MAX)
    } else {
        1
    };
    active.max_cap(cx, a, declared) >= need
}

/// [`can_block`] with attacker `a`, which the caller read from row `row`.
pub(crate) fn can_block_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    a: &Unit,
    row: usize,
    mine: &Blockers,
    active: &Active,
) -> bool {
    if !pair_may_block(cx, a, u, mine, active) {
        return false;
    }
    // CR 509.1a: a creature already blocking is not offered the same attacker again.
    if u.status & status::BLOCKING != 0 && blocks_pair(cx, u.obj.to_u32(), row) {
        return false;
    }
    if active.has_max_blockers() && !has_room(cx, a, row, active) {
        return false;
    }
    let min = active
        .min_blockers_of(cx, a)
        .max(if menace_blocker_point(u) { 2 } else { 0 });
    let need_others = usize::from(min).saturating_sub(blockers_of(cx, row) + 1);
    if need_others == 0 {
        return true;
    }
    let mut others = 0usize;
    for slot in super::super::members(&mine.offered(), 0) {
        if other_partner(cx, a, (row, u.obj.slot), slot, mine, active).is_some() {
            others += 1;
            if others >= need_others {
                return true;
            }
        }
    }
    false
}

/// Attackers one block list reads once: the rows that attack `seat`, in row
/// order. A row's answer depends on the combat row and the defending seat
/// only, and nothing between two pairs of one list changes either, so the
/// list reads it here and not once per blocker. It lives for one call of
/// `options`.
pub(super) struct Attackers {
    units: [Option<(u16, Unit)>; WIDTH],
    n: usize,
    /// The first row that did not fit; rows from here are read pair by pair.
    rest: usize,
}

/// Attackers [`Attackers`] keeps (about 3 KB on the stack).
const WIDTH: usize = 64;

impl Attackers {
    /// Reads the attackers of `seat`, only row `only` when it is `Some`.
    #[inline(never)]
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        only: Option<usize>,
    ) -> Self {
        let rows = super::super::n_rows(cx.g);
        let mut out = Self {
            units: [None; WIDTH],
            n: 0,
            rest: rows,
        };
        for row in 0..rows {
            if only.is_some_and(|o| o != row) {
                continue;
            }
            let Some(a) = attacker_unit(cx, row, seat) else {
                continue;
            };
            let Some(at) = out.units.get_mut(out.n) else {
                out.rest = row;
                break;
            };
            *at = Some((row as u16, a));
            out.n += 1;
        }
        out
    }

    /// The `k`-th attacker's row and unit; `None` past the last.
    #[inline]
    pub(super) fn get(&self, k: usize) -> Option<&(u16, Unit)> {
        self.units.get(k).and_then(Option::as_ref)
    }

    /// The first row not kept.
    #[inline]
    pub(super) const fn rest(&self) -> usize {
        self.rest
    }
}

/// The creatures on the battlefield that may block for `seat` now (CR 509.1a),
/// the mask of landwalk land predicates `seat` controls when landwalk applies
/// (CR 702.14a-c, 613.1f), and the live Ring-bearer set when rules exist
/// (CR 701.54c), collected once per declaration pass.
#[inline(never)]
pub(crate) fn blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Blockers {
    use gx_view::derive::Buffer as _;
    let field = super::super::field(cx);
    let mut slots = [0u32; super::super::super::activate::SLOT_WORDS];
    let may_walk = cx.env.derive.prog.has_landwalk()
        || gx_view::chars::granted_high_water(cx.d.view().chars_spill) != 0;
    let (basic, want_mask) = if may_walk {
        landwalk::needed_lands(cx, seat)
    } else {
        ([0; 5], 0)
    };
    let mut lands = 0u16;
    let mut unless = super::super::rule::UnlessCache::EMPTY;
    for p in super::super::members(&field, 0) {
        if super::super::unit(cx, p).is_some_and(|u| {
            blocker(&u, seat) && super::super::rule::may_block(cx, &u, seat, &mut unless)
        }) && let Some(w) = slots.get_mut(p / 32)
        {
            *w |= 1 << (p % 32);
        }
        if lands & want_mask != want_mask {
            lands |= landwalk::land_mask(cx, p, seat, &basic, want_mask & !lands);
        }
    }
    let bearers = if cx.env.derive.prog.has_rules() {
        super::super::require::ring_bearers(cx.g, cx.env.derive.prog)
    } else {
        super::super::require::RingBearers::EMPTY
    };
    Blockers {
        seat,
        slots,
        more: [0; super::super::super::activate::SLOT_WORDS],
        lands,
        bearers,
    }
}

/// Row `row`'s attacker when it is live and attacks `seat` or a permanent
/// `seat` controls.
pub(crate) fn attacker_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
    seat: u8,
) -> Option<Unit> {
    if !attacks(cx, row, seat) {
        return None;
    }
    let c = super::super::row(cx.g, row)?;
    let s = gx_state::store::resolve(
        cx.g.regions().slots,
        gx_state::store::ObjRef::from_u32(c.obj),
    )?;
    super::super::unit(cx, s as usize)
}

/// Engine point (CR 702.111a): menace read as binding the creature that has
/// it when it blocks, so a lone menace blocker is refused. Debug builds only.
#[cold]
fn menace_blocker_point(u: &Unit) -> bool {
    u.any(kw::MENACE) && gx_state::mutant::on("menace-blocker-needs-partner")
}

/// See [`owed_menace`].
#[cold]
fn menace_second_point() -> bool {
    gx_state::mutant::on("menace-second-blocker-not-owed")
}

/// CR 509.1b and the evasion keywords: whether `b` may block `a`.
pub fn evasion_allows(a: &Unit, b: &Unit) -> bool {
    const ARTIFACT: u16 = 1;
    const BLACK: u8 = 1 << 2;
    // 702.9b flying, 702.17b reach; 702.31b horsemanship.
    let (fa, fb) = sides(gx_state::mutant::on("flying-read-on-the-blocker"), a, b);
    let flying = (!flies(fa) || flies(fb) || (fb.any(kw::REACH) && !reach_point()))
        && !(flies(fb) && !flies(fa) && flier_point());
    let (ha, hb) = sides(
        gx_state::mutant::on("horsemanship-read-on-the-blocker"),
        a,
        b,
    );
    let horse = if horse_point() {
        a.any(kw::HORSEMANSHIP) == b.any(kw::HORSEMANSHIP)
    } else {
        !ha.any(kw::HORSEMANSHIP) || hb.any(kw::HORSEMANSHIP)
    };
    // 702.28b: shadow blocks and is blocked only by shadow.
    let shadow = a.any(kw::SHADOW) == b.any(kw::SHADOW) || shadow_point(a, b);
    // 702.36b fear: artifact creatures and black creatures only.
    let fear = !a.any(kw::FEAR)
        || (b.types & ARTIFACT != 0 && !fear_point())
        || (b.colours & BLACK != 0 && !fear_artifact_point());
    // 702.13b intimidate: artifact creatures and creatures sharing a colour.
    let (ia, ib) = sides(gx_state::mutant::on("intimidate-read-on-the-blocker"), a, b);
    let intim = !ia.any(kw::INTIMIDATE)
        || (ib.types & ARTIFACT != 0 && !intimidate_colour_point())
        || if intimidate_fear_point() {
            ib.colours & BLACK != 0
        } else {
            ib.colours & ia.colours & 0x1f != 0
        };
    // 702.118b skulk: no creature with greater power.
    // Engine point `skulk-blocked-by-less-only` (wrong): an equal power blocks no more.
    let (sa, sb) = sides(gx_state::mutant::on("skulk-read-on-the-blocker"), a, b);
    let skulk = !sa.any(kw::SKULK)
        || if gx_state::mutant::on("skulk-blocked-by-less-only") {
            sb.power < sa.power
        } else {
            sb.power <= sa.power
        };
    // 702.16f, 702.16j: not by a creature with a colour it has protection from,
    // or any creature when it has protection from everything.
    let prot = (a.protection & gx_view::chars::PROTECTION_EVERYTHING == 0 || everything_point())
        && a.protection & b.colours & 0x1f == 0;
    flying && horse && shadow && fear && intim && skulk && prot
}

/// Live blockers of attacker row `row`: `(total, declared)`.
pub(in crate::control::combat) fn blocker_counts<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> (usize, usize) {
    let (mut total, mut declared) = (0, 0);
    for p in 0..super::super::n_pairs(cx.g) {
        let Some(pr) = super::super::pair(cx.g, p) else {
            continue;
        };
        if pr.attacker as usize == row
            && let Some(b) = super::super::row(cx.g, pr.blocker as usize)
                .filter(|b| super::super::is(cx.g, b, combat_role::BLOCKER))
        {
            total += 1;
            if b.flags & combat_flag::ENTERED == 0 {
                declared += 1;
            }
        }
    }
    (total, declared)
}

impl Blockers {
    /// Adds the creatures of this seat that already block and may block another
    /// attacker: fewer pairs than `1 +` their [`Active::extra_blocks`] (CR 509.1a); and the
    /// tapped ones that may block all the same ([`Active::blocks_tapped`]).
    #[inline(never)]
    pub(in super::super) fn with_extra<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        active: &Active,
    ) -> Self {
        if !active.has_block_extra() && !active.has_despite() {
            return self;
        }
        let field = super::super::field(cx);
        let mut unless = super::super::rule::UnlessCache::EMPTY;
        for p in super::super::members(&field, 0) {
            let Some(u) = super::super::unit(cx, p) else {
                continue;
            };
            let first = u.status & status::BLOCKING == 0;
            let tapped = u.status & status::TAPPED != 0;
            if first && !tapped
                || !blocker_ready(&u, self.seat)
                || tapped && !active.blocks_tapped(cx, &u)
                || !super::super::rule::may_block(cx, &u, self.seat, &mut unless)
            {
                continue;
            }
            let room = usize::from(active.extra_blocks(cx, &u));
            if (first || room != 0)
                && blocks_made(cx, u.obj.to_u32()) <= room
                && let Some(w) = self.more.get_mut(p / 32)
            {
                *w |= 1 << (p % 32);
            }
        }
        self
    }

    /// The creatures that may be offered a block: a first block, or one more.
    pub(in super::super) fn offered(&self) -> SlotSet {
        let mut all = self.slots;
        for (a, m) in all.iter_mut().zip(&self.more) {
            *a |= m;
        }
        all
    }

    /// Whether slot `slot` may be offered a block.
    pub(in super::super) fn offers(&self, slot: usize) -> bool {
        self.offered()
            .get(slot / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0)
    }
}

/// Whether the blocker object `obj` already has a pair with attacker row `arow`.
pub(super) fn blocks_pair<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    arow: usize,
) -> bool {
    (0..super::super::n_pairs(cx.g)).any(|p| {
        super::super::pair(cx.g, p).is_some_and(|pr| {
            usize::from(pr.attacker) == arow
                && super::super::row(cx.g, usize::from(pr.blocker)).is_some_and(|b| b.obj == obj)
        })
    })
}

/// Block pairs naming the blocker object `obj` (CR 509.1a).
pub(super) fn blocks_made<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> usize {
    let Some(brow) = (0..super::super::n_rows(cx.g)).find(|&r| {
        super::super::row(cx.g, r)
            .is_some_and(|c| c.obj == obj && super::super::is(cx.g, &c, combat_role::BLOCKER))
    }) else {
        return 0;
    };
    (0..super::super::n_pairs(cx.g))
        .filter(|&p| super::super::pair(cx.g, p).is_some_and(|pr| usize::from(pr.blocker) == brow))
        .count()
}

/// Live blockers of attacker row `row`.
pub(super) fn blockers_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> usize {
    blocker_counts(cx, row).0
}

/// An attacker attacking `seat` with at least one declared blocker and fewer
/// total blockers than its minimum-blocker floor (CR 509.1b, 509.4b, 702.111b).
pub(crate) fn owed_min_blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    active: &Active,
) -> Option<usize> {
    // Engine point (CR 702.111b): a lone declared blocker of a menace attacker
    // owes no second one. Debug builds only.
    if menace_second_point() {
        return None;
    }
    (0..super::super::n_rows(cx.g)).find(|&row| {
        let (total, declared) = blocker_counts(cx, row);
        declared > 0
            && attacker_unit(cx, row, seat)
                .is_some_and(|a| total < usize::from(active.min_blockers_of(cx, &a)))
    })
}

/// CR 509.1a, 702.147a: an untapped, non-decayed creature `seat` controls.
pub(super) fn blocker(u: &Unit, seat: u8) -> bool {
    blocker_any(u, seat) && u.status & status::BLOCKING == 0
}

/// [`blocker`] whether or not it already blocks.
fn blocker_any(u: &Unit, seat: u8) -> bool {
    blocker_ready(u, seat) && u.status & status::TAPPED == 0
}

/// [`blocker_any`] whether or not it is tapped.
fn blocker_ready(u: &Unit, seat: u8) -> bool {
    u.controller == seat
        && u.types & ty::CREATURE != 0
        && (!u.any(kw::DECAYED) || gx_state::mutant::on("decayed-can-block"))
        && !(u.any(kw::MENACE) && gx_state::mutant::on("menace-cannot-block"))
        && u.status & status::ATTACKING == 0
}

/// Whether row `row` is a live attacker whose defending player is `seat`.
pub(super) fn attacks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
    seat: u8,
) -> bool {
    let Some(c) = super::super::row(cx.g, row) else {
        return false;
    };
    // CR 506.4c, 508.5, 802.4a: one whose attacked planeswalker or battle is gone or in other
    // hands may still be blocked, by the player who was defending it.
    let mut by = super::super::defended_of(cx.g, row as u16);
    // Engine point (CR 310.9c): wrong, the seat after the battle's protector blocks for it.
    if gx_state::mutant::on("battle-blocked-by-next-seat")
        && let Some((of, true)) =
            super::super::defended::permanent_seat(&cx.g.regions(), &cx.d.view(), c.target)
    {
        by = Some(((usize::from(of) + 1) % cx.seats()) as u8);
    }
    // Engine point (CR 802.4a): a blocker may block a creature attacking anyone.
    super::super::is(cx.g, &c, combat_role::ATTACKER)
        && (by == Some(seat) || gx_state::mutant::on("blocker-blocks-any-attacker"))
}
