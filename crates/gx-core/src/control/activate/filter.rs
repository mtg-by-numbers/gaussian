//! `gx-core::control::activate::filter`: the mana that a mana ability with a mana cost takes from the
//! pool while something else is paid for (CR 601.2g, 601.2h, 605.1a, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "A source that costs mana".
//!
//! The listing counts such a source as a conversion (`mana::coupled`): some mana the other sources
//! make goes into its cost and its yield comes out. Its cost can often be paid with different units
//! of the pool. [`spare`] takes those after which the payment around it goes on, the ones that bring
//! it nearer first.

use gx_prog::spell::{Ability, GENERIC, Pips, SNOW, leg};
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;

use super::potential::coupled::own_cost_admit;
use super::{
    Bar, Ctx, GameStore, SLOT_WORDS, StepError, ability_of, costs, coupled_ready,
    potential::{chosen_ty, coupled, free, life_cost, merge_all},
    try_potential_into_without_life, try_ready, walk,
};
use crate::control::cast::autopay::pure_ops_admit;
use crate::control::{FrameKind, FrameRef};
use crate::cost::WidePips;
use crate::judge::Answer;
use crate::mana::{self, Supply};

mod after;
mod judged;
use after::After;
use judged::{Judged, picked};

/// Largest generic part of a cost whose units are tried one by one ([`ways`]).
const DEPTH: usize = 2;

/// What one call reads once: the seat, the locked total and the bar.
struct Probe<'a> {
    seat: u8,
    total: &'a WidePips,
    admit: u128,
    bar: &'a Bar,
    /// Whether a filter without a limit must bring the payment nearer
    /// ([`After::nearer`]): not once the seat has activated it.
    nearer: bool,
    /// The cast whose convoke, improvise or delve may pay a part of the total
    /// ([`After::pays`]); `None` counts mana alone.
    help: Option<FrameRef>,
}

/// The units the cost of filter `ab` takes from `pool` (own units admitted by
/// `admit`) so that the state after it pays the locked total, or `None` when
/// no way does (CR 601.2g, 605.3a): the first of [`ways`]. A way `judge` refuses is none.
fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Probe<'_>,
    (slot, ab, cap): (u16, &Ability<'_>, u8),
    (pool, admit): (&[u32; unit::CELLS], u128),
    judge: Option<&Judged>,
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    if mana::plan(pool, &ab.cost, admit).is_none() {
        return Ok(None);
    }
    let after = After::of(cx, p, (slot, ab, cap))?;
    let refused = |t: &_| judge.is_some_and(|j| j.steps(t) == Err(Answer::No));
    Ok(ways(ab, (pool, admit), &|t| {
        after.pays(p, pool, t) && !refused(t)
    }))
}

/// The slots a potential leaves out once the filter in `slot` is activated: its own, unless it can be
/// activated any number of times, and the reserved source.
fn skipped(p: &Probe<'_>, slot: u16, cap: u8) -> [Option<u16>; 2] {
    let filter = (cap != mana::coupled::REPEAT).then_some(slot);
    [filter, p.bar.reserved()]
}

/// The first way to take the cost of filter `ab` from `pool` that `pays`: what [`mana::plan`]
/// takes when that does, else, for a cost of one or two generic units over the
/// mana the cost admits, the first way (cells in order, the coloured part as planned) that
/// does, so the units spent are the ones the total needs least; for a larger
/// generic cost that leaves one or two units, the first way to choose the
/// units it leaves ([`keep_way`]).
pub(super) fn ways(
    ab: &Ability<'_>,
    (pool, admit): (&[u32; unit::CELLS], u128),
    pays: &dyn Fn(&[u16; unit::CELLS]) -> bool,
) -> Option<[u16; unit::CELLS]> {
    let base = mana::plan(pool, &ab.cost, admit)?;
    if pays(&base) {
        return Some(base);
    }
    let g = usize::from(ab.cost.get(GENERIC).copied().unwrap_or(0));
    // Engine point (wrong): any restricted unit in the pool ends the choice.
    let ends = gx_state::mutant::on("filter-choice-ends-on-restricted-mana")
        && (pool.iter()).any(|&c| unit::count(c) > 0 && unit::class(unit::key_of(c)) != 0);
    if g == 0 || ab.cost.get(SNOW).copied().unwrap_or(0) != 0 || ends {
        return None;
    }
    let mut colour: Pips = ab.cost;
    colour[GENERIC] = 0;
    let fixed = mana::plan(pool, &colour, admit)?;
    // Restricted mana pays this cost only where the cost admits it (CR 106.6). Engine
    // point (wrong): it never does.
    let plain = gx_state::mutant::on("filter-choice-skips-restricted-mana");
    let may = |c: &&u32| {
        let key = unit::key_of(**c);
        mana::admits(admit, key) && !(plain && unit::class(key) != 0)
    };
    let left = |i: usize, t: &[u16; unit::CELLS]| {
        let have = pool.get(i).filter(may).map_or(0, |&c| unit::count(c));
        have.saturating_sub(t.get(i).copied().unwrap_or(0))
    };
    if g > DEPTH {
        return keep_way(pays, fixed, &left, g);
    }
    for i in 0..unit::CELLS {
        let mut one = fixed;
        let Some(x) = one.get_mut(i).filter(|_| left(i, &fixed) > 0) else {
            continue;
        };
        *x += 1;
        if g == 1 {
            if pays(&one) {
                return Some(one);
            }
            continue;
        }
        for j in i..unit::CELLS {
            let mut two = one;
            let Some(y) = two.get_mut(j).filter(|_| left(j, &one) > 0) else {
                continue;
            };
            *y += 1;
            if pays(&two) {
                return Some(two);
            }
        }
    }
    None
}

/// [`way`] for a generic cost of `g` units past [`DEPTH`]: every unit the
/// coloured part `fixed` leaves goes to it but one or two, tried in cell
/// order (CR 601.2g, 605.3a: the units kept are the ones the total needs);
/// `None` when more are left over or no choice `pays`.
fn keep_way(
    pays: &dyn Fn(&[u16; unit::CELLS]) -> bool,
    fixed: [u16; unit::CELLS],
    left: &dyn Fn(usize, &[u16; unit::CELLS]) -> u16,
    g: usize,
) -> Option<[u16; unit::CELLS]> {
    if gx_state::mutant::on("filter-pool-spends-planned") {
        return None;
    }
    let mut all = fixed;
    for (i, t) in all.iter_mut().enumerate() {
        *t += left(i, &fixed);
    }
    let spare = |i: usize, t: &[u16; unit::CELLS]| t.get(i) > fixed.get(i);
    let free = (0..unit::CELLS)
        .map(|i| usize::from(left(i, &fixed)))
        .sum::<usize>();
    match free.checked_sub(g)? {
        1 => (0..unit::CELLS).filter(|&i| spare(i, &all)).find_map(|i| {
            let mut one = all;
            *one.get_mut(i)? -= 1;
            pays(&one).then_some(one)
        }),
        2 => (0..unit::CELLS).filter(|&i| spare(i, &all)).find_map(|i| {
            let mut one = all;
            *one.get_mut(i)? -= 1;
            (i..unit::CELLS).filter(|&j| spare(j, &one)).find_map(|j| {
                let mut two = one;
                *two.get_mut(j)? -= 1;
                pays(&two).then_some(two)
            })
        }),
        _ => None,
    }
}

/// Whether units the cost of mana ability `ab` of the permanent in `slot` could take surely end the
/// payment of frame `parent`; `None` where the judge is not asked ([`Judged::of`]).
pub(super) fn judge<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    parent: FrameRef,
    of: (u16, &Ability<'_>),
) -> Result<Option<impl Fn(&[u16; unit::CELLS]) -> bool + use<J, L, G, C>>, StepError> {
    let judge = Judged::of(cx, parent, of)?;
    Ok(judge.map(|j| move |t: &[u16; unit::CELLS]| j.steps(t) == Err(Answer::No)))
}

/// The units mana ability `ab`'s cost takes from the pool when it is paid
/// inside the payment of frame `parent` (CR 601.2g, 605.3a): [`way`] over the
/// parent's locked total, one that brings it nearer first, else what
/// [`mana::plan`] takes; `None` when the pool
/// cannot pay the cost. Nothing but the plan outside a payment or for an
/// ability that is no mana ability.
pub(super) fn spare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, admit): (u8, u16, u128),
    parent: FrameRef,
    ab: &Ability<'_>,
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    let cells = mana::pool(cx.g, seat);
    let Some(base) = mana::plan(&cells, &ab.cost, admit) else {
        return Ok(None);
    };
    // One kind of unit, or no unit left over: there is no other way to pay it.
    let kinds = cells.iter().filter(|&&c| unit::count(c) > 0).count();
    let over = cells.iter().zip(&base).any(|(&c, &t)| unit::count(c) > t);
    let asks = matches!(parent.kind, FrameKind::Cast | FrameKind::Activate);
    if !ab.mana || !asks || kinds < 2 || !over {
        return Ok(Some(base));
    }
    let total = cx.read_plan(parent.at as usize);
    let bar = crate::control::pay::bar(cx, parent)?;
    let mut p = Probe {
        seat,
        total: &total,
        admit: crate::control::admit::admit(cx, parent)?,
        bar: &bar,
        nearer: true,
        help: None,
    };
    let cap = if coupled::shaped(ab) {
        coupled_ready(cx, seat, slot, ab)
    } else {
        0
    };
    let (f, state) = ((slot, ab, cap), (&cells, admit));
    let judge = Judged::of(cx, parent, (slot, ab))?;
    let take = picked(cx, &mut p, f, state, (parent, judge.as_ref()))?;
    Ok(Some(take.unwrap_or(base)))
}

/// The first [`way`] to pay the cost of filter `f` from the pool: one that brings the payment of
/// frame `parent` nearer, with what helps to pay beside mana if mana alone does not do, else one
/// that keeps it payable. A way `judge` refuses is none.
fn spared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    f: (u16, &Ability<'_>, u8),
    state: (&[u32; unit::CELLS], u128),
    (parent, judge): (FrameRef, Option<&Judged>),
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    (p.help, p.nearer) = (None, true);
    let mut w = way(cx, p, f, state, judge)?;
    // Mana alone does not pay the rest: a creature or a card may still help
    // (CR 702.51a, 702.66a; #6953). Engine point (wrong): that is not counted.
    if w.is_none()
        && crate::control::cast::convoke::tap_pay_face(cx, parent)?.is_some()
        && !gx_state::mutant::on("filter-choice-forgets-help")
    {
        p.help = Some(parent);
        w = way(cx, p, f, state, judge)?;
    }
    // A seat may also activate the filter for no gain, and then keeps what pays.
    if w.is_none() && f.2 == mana::coupled::REPEAT {
        p.nearer = false;
        w = way(cx, p, f, state, judge)?;
    }
    Ok(w)
}
