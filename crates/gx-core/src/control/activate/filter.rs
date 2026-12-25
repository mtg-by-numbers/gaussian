//! `gx-core::control::activate::filter`: automatic payment through a mana
//! source that costs mana (CR 601.2g, 601.2h, 605.1a, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment", rule 4.
//!
//! The listing counts such a source as a conversion (`mana::coupled`): some
//! mana the other sources make goes into its cost and its yield comes out. The
//! activation pays its own cost from the pool, so the rule floats exactly what
//! the cost needs first, then activates the source:
//!
//! 1. A **filter** is a mana ability of the coupled shape (a mana cost,
//!    optional `{T}`, a self sacrifice, counter removal or a limit) that is
//!    ready, adds constant mana (or one counted amount) and, for a `{T}` one, whose source can pay it.
//! 2. A filter whose cost the pool pays now is activated when the pool the
//!    payment leaves, its yield and what every other source could add still pay
//!    the locked total.
//! 3. Else the lowest-slot plain mechanical source whose mana, floated, makes
//!    that true for some filter within [`DEPTH`] floats: the filter's payers
//!    are floated before the filter, never after it, so the activation's own
//!    payment spends exactly them. A source whose mana the payment does not
//!    admit is one only for a filter whose cost admits it (CR 106.6, 605.1a).
//!
//! A source with one ability for each colour is a filter for each, and the rule
//! meets the colour the total lacks last. So a filter whose first try fails is asked
//! of the board as it stands ([`refuted`]): one potential, shared by the filters of one
//! source, in place of one for each set of floats that cannot help.
//!
//! Run only when the mechanical rule cannot pay and no life or sacrifice
//! source can, and only on a supply that holds a coupled entry, so a board
//! without such a source runs one potential and nothing more. A limit past
//! [`DEPTH`] units of cost or [`CANDS`] sources gives no step: the window is
//! posed as without the option. A restricted unit in the pool pays a cost that
//! admits it like any other, and stays in the pool else (CR 106.6; #6921).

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
use judged::{Judged, ends, picked};

/// Most units of one filter's cost the rule floats before it.
const DEPTH: usize = 2;

/// Most plain sources and filters the step looks at; more gives no step.
const CANDS: usize = 16;

/// A ready ability and where it is: slot, index.
type At = (u16, u8);

/// What one call reads once: the seat, the locked total, the bar and the
/// two candidate lists.
struct Probe<'a> {
    seat: u8,
    total: &'a WidePips,
    admit: u128,
    bar: &'a Bar,
    plains: [At; CANDS],
    n_plains: usize,
    /// Plain sources whose mana the payment does not admit: each may pay a
    /// filter's cost (CR 106.6, 605.1a), past [`CANDS`] left out.
    costs: [At; CANDS],
    n_costs: usize,
    /// No mana ability the walk met shares a resource with another source
    /// ([`independent`]).
    apart: bool,
    /// Whether a filter without a limit must bring the payment nearer
    /// ([`After::nearer`]): not once the seat has activated it.
    nearer: bool,
    /// The cast whose convoke, improvise or delve may pay a part of the total
    /// ([`After::pays`]); `None` counts mana alone.
    help: Option<FrameRef>,
}

/// The question [`refuted`] asks, kept over the filters of one step.
struct Kept {
    /// Its answer for this filter, once asked.
    no: Option<bool>,
    /// The potential it was last asked of: the source left out, its budget and
    /// the life reserved.
    of: Option<(u16, u8, u32)>,
    /// Whether that potential is complete.
    whole: bool,
    s: Supply,
}

impl Kept {
    /// Whether the potential kept leaves `slot` out: then the question for
    /// another filter of that source walks nothing.
    fn holds(&self, slot: u16) -> bool {
        self.of.is_some_and(|(s, _, _)| s == slot)
    }
}

/// The next activation of the rule's filter step (module doc), `None` when
/// there is no filter in reach.
pub(crate) fn try_first_filter_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &WidePips,
    admit: u128,
    full: Supply,
) -> Result<Option<At>, StepError> {
    let pool = mana::pool(cx.g, seat);
    if full.coupled.len == 0 || !mana::pays(&full, total, admit) {
        return Ok(None);
    }
    let mut p = Probe {
        seat,
        total,
        admit,
        bar: &bar,
        plains: [(0, 0); CANDS],
        n_plains: 0,
        costs: [(0, 0); CANDS],
        n_costs: 0,
        apart: !super::potential::manatrig::in_play(cx)?,
        nearer: true,
        help: None,
    };
    let mut filters = [(0u16, 0u8, 0u8); CANDS];
    let Some(n_filters) = candidates(cx, &mut p, &mut filters)? else {
        return Ok(None);
    };
    let mut kept = Kept {
        no: None,
        of: None,
        whole: false,
        s: full,
    };
    for &(slot, i, cap) in filters.iter().take(n_filters) {
        let f = (slot, i, cap);
        kept.no = None;
        // A restricted unit is spent by rules this step does not model, unless
        // it may pay the filter's cost (`mana::coupled::pays_cost`, CR 106.6).
        let own = own_cost_admit(cx, slot)?;
        if pool
            .iter()
            .any(|&c| unit::count(c) > 0 && !mana::coupled::pays_cost(unit::key_of(c), own))
        {
            continue;
        }
        if kept.holds(slot) && refuted(cx, &p, f, &mut kept)? {
            continue;
        }
        let mut floated = [(0u16, 0u8); DEPTH];
        if let Some(step) = reach(cx, (&p, &mut kept), f, pool, (&mut floated, 0))? {
            if step == (slot, i) && cap == mana::coupled::REPEAT && !ends(cx, &mut p, f, &pool)? {
                continue;
            }
            return Ok(Some(step));
        }
    }
    Ok(None)
}

/// Reads the ready plain sources into `p` and the ready filters (slot, index,
/// budget) into `filters`: how many filters, `None` past [`CANDS`] of either.
fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    filters: &mut [(u16, u8, u8); CANDS],
) -> Result<Option<usize>, StepError> {
    let (mut n_filters, mut over) = (0usize, false);
    walk(cx, p.seat, true, true, |cx, slot, mut want| {
        if p.bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            over |= !record_cand(cx, p, (slot, i, &ab), (filters, &mut n_filters))?;
        }
        Ok(true)
    })?;
    Ok((!over).then_some(n_filters))
}

/// Classifies one ability of `slot` into `filters` or `p.plains`; `false` when
/// either list is past [`CANDS`].
fn record_cand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &mut Probe<'_>,
    (slot, i, ab): (u16, u8, &Ability<'_>),
    (filters, n_filters): (&mut [(u16, u8, u8); CANDS], &mut usize),
) -> Result<bool, StepError> {
    p.apart &= !ab.mana || independent(ab);
    if !ab.mana || p.bar.bars(slot, ab) {
        return Ok(true);
    }
    let pure = pure_ops_admit(ab, p.admit) != 0;
    if coupled::shaped(ab) {
        if !pure && !counted_filter_admit(cx, p.seat, slot, ab, p.admit) {
            return Ok(true);
        }
        let cap = coupled_ready(cx, p.seat, slot, ab);
        if cap == 0 {
            return Ok(true);
        }
        let Some(f) = filters.get_mut(*n_filters) else {
            limit::hit(Limit::FilterCands);
            return Ok(false);
        };
        (*f, *n_filters) = ((slot, i, cap), *n_filters + 1);
    } else if pure && plain(cx, p.seat, slot, ab)? {
        let Some(x) = p.plains.get_mut(p.n_plains) else {
            limit::hit(Limit::FilterCands);
            return Ok(false);
        };
        (*x, p.n_plains) = ((slot, i), p.n_plains + 1);
    } else if !pure && pure_ops_admit(ab, u128::MAX) != 0 && plain(cx, p.seat, slot, ab)? {
        if let Some(x) = p.costs.get_mut(p.n_costs) {
            (*x, p.n_costs) = ((slot, i), p.n_costs + 1);
        } else {
            limit::hit(Limit::FilterCands);
        }
    }
    Ok(true)
}

/// Whether `ab` is a pure counted filter whose steady board-counted yield is
/// admitted by `admit` (CR 601.2g, 605.3b, 608.2h): no targets, no side-effect
/// ops, and the same count [`coupled::counted_word`] reads for the listing.
#[cold]
#[inline(never)]
fn counted_filter_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    admit: u128,
) -> bool {
    use gx_prog::op::Opcode as O;
    if !ab.effect.targets.is_empty()
        || !ab.effect.ops.iter().all(|op| {
            [
                O::Ret,
                O::Load,
                O::Count,
                O::Add,
                O::Sub,
                O::Mul,
                O::Min,
                O::Max,
                O::Eq,
                O::Ne,
                O::Lt,
                O::Le,
                O::CountCounters,
                O::GetTally,
                O::Get,
                O::AddMana,
            ]
            .iter()
            .any(|&o| op.is(o))
        })
    {
        return false;
    }
    coupled::counted_word(cx, seat, slot, ab).is_some_and(|w| mana::admits(admit, unit::key_of(w)))
}

/// Whether `ab` is a plain mechanical source: ready, `{T}` and nothing else.
fn plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    Ok(ab.tap
        && free(ab)
        && ab.costs.is_empty()
        && !costs::sacrifices_self(ab)
        && life_cost(ab) == 0
        && try_ready(cx, seat, slot, ab, true)?)
}

/// Cost parts that concern the source alone: its sacrifice, its own limit of
/// uses, and a condition on the board that no float changes.
const OWN: [u8; 5] = [
    leg::SACRIFICE_SELF,
    leg::ONCE_PER_TURN,
    spell_legs::ONCE_EVER,
    leg::REQUIRES_CONTROL,
    spell_legs::REQUIRES_OPPONENT,
];

/// Whether what `ab` adds leaves what every other source adds as it is: it has
/// no cost part that draws on something two sources share (life, or another
/// permanent or card, CR 118.3).
fn independent(ab: &Ability<'_>) -> bool {
    ab.costs.iter().all(|l| OWN.contains(&l.kind))
}

/// Whether no set of floats makes filter `f` pay the locked total, by one
/// question on the board as it stands: do the pool and every source but `f` pay
/// its cost, and then, with its yield, the total?
///
/// # Why it is exact
///
/// It only ever says what [`reach`] would find. A float turns one plain source
/// into its mana in the pool. The potential holds that source already, as that
/// same mana or as a choice with that mana in it, and every other source adds the same
/// with it or without it. So each state [`After::pays`] can pass is one way to
/// use this potential, and the search here goes through all of them. Whatever
/// breaks one of these steps decides nothing: sources that share a resource or
/// a trigger on tapping for mana (`apart`), a source read narrower than it is
/// (`env.mana_approx`), a source of several alternatives (`multi`: the search
/// pays a cost with one unit of it only), too little room for every unit, or a
/// search that ran out of steps.
fn refuted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Probe<'_>,
    (slot, i, cap): (u16, u8, u8),
    kept: &mut Kept,
) -> Result<bool, StepError> {
    kept.no = Some(false);
    let prog = cx.env.derive.prog;
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i).filter(|_| p.apart) else {
        return Ok(false);
    };
    let of = (slot, cap, life_cost(&ab));
    if kept.of != Some(of) {
        let approx = cx.env.mana_approx;
        kept.s = Supply::of([0; unit::CELLS]);
        let skip = skipped(p, (slot, cap), &[]);
        let lost = p.bar.lost.as_ref();
        try_potential_into_without_life(
            cx,
            p.seat,
            (skip, lost, p.bar.outer_reserved()),
            p.bar.spends(of.2),
            (&mut kept.s, None, None),
        )?;
        kept.whole = approx == cx.env.mana_approx;
        kept.of = Some(of);
    }
    let s = &kept.s;
    if !kept.whole || s.multi.len != 0 || s.units() > u32::from(u8::MAX) / 2 {
        return Ok(false);
    }
    let mut added = [0; unit::CELLS];
    let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
    merge_all(cx, &mut added, &ab, p.seat, Some(slot), src);
    let cells = |c: &[u32; unit::CELLS]| c.iter().filter(|&&w| unit::count(w) > 0).count();
    let others = usize::from(s.coupled.len);
    if cells(&s.cells) + cells(&added) + mana::COUPLED_WORDS * others >= unit::CELLS
        || usize::from(s.flex.len) + others > mana::FLEX
    {
        return Ok(false);
    }
    let own = own_cost_admit(cx, slot)?;
    let no =
        mana::coupled::try_after(s, (&ab.cost, &added), p.total, (p.admit, own)) == Some(false);
    kept.no = Some(no);
    Ok(no)
}

/// The slots a potential leaves out: the `floated` sources, the filter in
/// `slot` unless it has a use left (a repeatable filter is read as it is), and
/// the reserved source.
fn skipped(p: &Probe<'_>, (slot, cap): (u16, u8), floated: &[At]) -> [u32; SLOT_WORDS] {
    let mut skip = [0u32; SLOT_WORDS];
    let filter = (cap != mana::coupled::REPEAT).then_some(slot);
    let slots = floated.iter().map(|&(s, _)| s);
    for s in slots.chain(filter).chain(p.bar.reserved()) {
        if let Some(w) = skip.get_mut(usize::from(s) / 32) {
            *w |= 1 << (s % 32);
        }
    }
    skip
}

/// The first activation of a way to pay the locked total through filter `f`
/// (its slot, index and activation budget) from `pool`, after the plain
/// sources in `floated[..n]` were activated: `f` itself when `pool` pays its
/// cost and the rest pays, else a plain source whose mana leads there. The first
/// state that does not pay asks [`refuted`] whether any can: most payments pay
/// at the first state, and cost nothing more.
fn reach<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (p, kept): (&Probe<'_>, &mut Kept),
    f: (u16, u8, u8),
    pool: [u32; unit::CELLS],
    (floated, n): (&mut [At; DEPTH], usize),
) -> Result<Option<At>, StepError> {
    let prog = cx.env.derive.prog;
    let (slot, i, cap) = f;
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(None);
    };
    let state = (&pool, own_cost_admit(cx, slot)?);
    let paid = mana::plan(&pool, &ab.cost, state.1).is_some();
    if paid {
        if way(cx, p, (slot, &ab, cap), state, (&*floated, n), None)?.is_some() {
            return Ok(Some((slot, i)));
        }
        if kept.no.is_none() {
            refuted(cx, p, f, kept)?;
        }
    }
    if kept.no == Some(true) || limit::over(Limit::Floats, n >= DEPTH && !paid) || n >= DEPTH {
        return Ok(None);
    }
    let plains = p.plains.iter().take(p.n_plains).map(|&x| (x, true));
    let costs = p.costs.iter().take(p.n_costs).map(|&x| (x, false));
    for (x, admitted) in plains.chain(costs) {
        if floated.iter().take(n).any(|&(s, _)| s == x.0) || x.0 == slot {
            continue;
        }
        let Some(xab) = ability_of(cx.g, &*cx.d, prog, x.0, x.1) else {
            continue;
        };
        // Mana the payment does not admit is floated only into this cost.
        if !admitted && pure_ops_admit(&xab, state.1) == 0 {
            continue;
        }
        let mut next = pool;
        let src = (chosen_ty(cx, x.0), mana::slot_is_snow(&*cx.d, x.0));
        merge_all(cx, &mut next, &xab, p.seat, Some(x.0), src);
        if let Some(w) = floated.get_mut(n) {
            *w = x;
        }
        if reach(cx, (p, &mut *kept), f, next, (&mut *floated, n + 1))?.is_some() {
            return Ok(Some(x));
        }
        if kept.no == Some(true) {
            break;
        }
    }
    Ok(None)
}

/// The units the cost of filter `ab` takes from `pool` (own units admitted by
/// `admit`) so that the state after it pays the locked total, or `None` when
/// no way does (CR 601.2g, 605.3a): the first of [`ways`]. A way `judge` refuses is none.
fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Probe<'_>,
    (slot, ab, cap): (u16, &Ability<'_>, u8),
    (pool, admit): (&[u32; unit::CELLS], u128),
    (floated, n): (&[At; DEPTH], usize),
    judge: Option<&Judged>,
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    if mana::plan(pool, &ab.cost, admit).is_none() {
        return Ok(None);
    }
    let floated = floated.get(..n).unwrap_or(&[]);
    let after = After::of(cx, p, (slot, ab, cap), floated)?;
    let refused = |t: &_| judge.is_some_and(|j| j.steps(t) == Err(Answer::No));
    Ok(ways(ab, (pool, admit), &|t| {
        after.pays(p, pool, t) && !refused(t)
    }))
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
        plains: [(0, 0); CANDS],
        n_plains: 0,
        costs: [(0, 0); CANDS],
        n_costs: 0,
        apart: false,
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
    let none = [(0u16, 0u8); DEPTH];
    (p.help, p.nearer) = (None, true);
    let mut w = way(cx, p, f, state, (&none, 0), judge)?;
    // Mana alone does not pay the rest: a creature or a card may still help
    // (CR 702.51a, 702.66a; #6953). Engine point (wrong): that is not counted.
    if w.is_none()
        && crate::control::cast::convoke::tap_pay_face(cx, parent)?.is_some()
        && !gx_state::mutant::on("filter-choice-forgets-help")
    {
        p.help = Some(parent);
        w = way(cx, p, f, state, (&none, 0), judge)?;
    }
    // Automatic payment counts on the units that bring it nearer; a seat may
    // also activate the filter for no gain, and then keeps what pays.
    if w.is_none() && f.2 == mana::coupled::REPEAT {
        p.nearer = false;
        w = way(cx, p, f, state, (&none, 0), judge)?;
    }
    Ok(w)
}
