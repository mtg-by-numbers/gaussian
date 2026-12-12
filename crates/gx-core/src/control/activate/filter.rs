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
//!    ready, adds constant mana and, for a `{T}` one, whose source can pay it.
//! 2. A filter whose cost the pool pays now is activated when the pool the
//!    payment leaves, its yield and what every other source could add still pay
//!    the locked total.
//! 3. Else the lowest-slot plain mechanical source whose mana, floated, makes
//!    that true for some filter within [`DEPTH`] floats: the filter's payers
//!    are floated before the filter, never after it, so the activation's own
//!    payment spends exactly them.
//!
//! Run only when the mechanical rule cannot pay and no life or sacrifice
//! source can, and only on a supply that holds a coupled entry, so a board
//! without such a source runs one potential and nothing more. A restricted
//! unit in the pool that may not pay an ability's cost, a limit past [`DEPTH`] units of cost or [`CANDS`] sources
//! gives no step: the window is posed as without the option.

use gx_prog::spell::{Ability, GENERIC, Pips, SNOW};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Bar, Ctx, GameStore, SLOT_WORDS, StepError, ability_of, costs, coupled_ready,
    potential::{chosen_ty, coupled, free, life_cost, merge_all},
    try_potential_into_without, try_potential_into_without_life, try_ready, walk,
};
use crate::control::cast::autopay::pure_ops_admit;
use crate::control::{FrameKind, FrameRef};
use crate::cost::WidePips;
use crate::mana::{self, Supply};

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
}

/// The next activation of the rule's filter step (module doc), `None` when
/// there is no filter in reach.
pub(crate) fn try_first_filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &WidePips,
    admit: u128,
) -> Result<Option<At>, StepError> {
    let pool = mana::pool(cx.g, seat);
    // A restricted unit is spent by rules this step does not model, unless
    // it may pay an ability's cost (`mana::coupled::pays_cost`).
    if pool
        .iter()
        .any(|&c| unit::count(c) > 0 && !mana::coupled::pays_cost(unit::key_of(c)))
    {
        return Ok(None);
    }
    let mut full = Supply::of([0; unit::CELLS]);
    try_potential_into_without(
        cx,
        seat,
        ([bar.reserved(), None], bar.lost.as_ref()),
        &mut full,
    )?;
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
    };
    let mut filters = [(0u16, 0u8, 0u8); CANDS];
    let Some(n_filters) = candidates(cx, &mut p, &mut filters)? else {
        return Ok(None);
    };
    for &(slot, i, cap) in filters.iter().take(n_filters) {
        let mut floated = [(0u16, 0u8); DEPTH];
        if let Some(step) = reach(cx, &p, (slot, i, cap), pool, (&mut floated, 0))? {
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
    let (seat, admit, bar) = (p.seat, p.admit, p.bar);
    let (mut n_filters, mut over) = (0usize, false);
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if !ab.mana || bar.bars(slot, &ab) || pure_ops_admit(&ab, admit) == 0 {
                continue;
            }
            if coupled::shaped(&ab) {
                let cap = coupled_ready(cx, seat, slot, &ab);
                match filters.get_mut(n_filters) {
                    Some(f) if cap > 0 => (*f, n_filters) = ((slot, i, cap), n_filters + 1),
                    None if cap > 0 => over = true,
                    _ => {}
                }
            } else if plain(cx, seat, slot, &ab)? {
                match p.plains.get_mut(p.n_plains) {
                    Some(x) => (*x, p.n_plains) = ((slot, i), p.n_plains + 1),
                    None => over = true,
                }
            }
        }
        Ok(true)
    })?;
    Ok((!over).then_some(n_filters))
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
/// cost and the rest pays, else a plain source whose mana leads there.
fn reach<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Probe<'_>,
    f: (u16, u8, u8),
    pool: [u32; unit::CELLS],
    (floated, n): (&mut [At; DEPTH], usize),
) -> Result<Option<At>, StepError> {
    let prog = cx.env.derive.prog;
    let (slot, i, cap) = f;
    let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(None);
    };
    let state = (&pool, mana::coupled::COST_ADMIT);
    if way(cx, p, (slot, &ab, cap), state, (&*floated, n))?.is_some() {
        return Ok(Some((slot, i)));
    }
    if n >= DEPTH {
        return Ok(None);
    }
    for k in 0..p.n_plains {
        let Some(&x) = p.plains.get(k) else { break };
        if floated.iter().take(n).any(|&(s, _)| s == x.0) || x.0 == slot {
            continue;
        }
        let Some(xab) = ability_of(cx.g, &*cx.d, prog, x.0, x.1) else {
            continue;
        };
        let mut next = pool;
        let src = (chosen_ty(cx, x.0), mana::slot_is_snow(&*cx.d, x.0));
        merge_all(cx, &mut next, &xab, p.seat, src);
        if let Some(w) = floated.get_mut(n) {
            *w = x;
        }
        if reach(cx, p, f, next, (&mut *floated, n + 1))?.is_some() {
            return Ok(Some(x));
        }
    }
    Ok(None)
}

/// What is left to pay the locked total with once a filter is activated, before
/// its cost is taken from the pool: the same whichever units pay it, so one
/// walk of the board answers every way to pay the cost.
struct After {
    /// The pool with the floated sources' mana, and every source left.
    s: Supply,
    /// What the filter adds.
    added: [u32; unit::CELLS],
}

impl After {
    /// With the plain sources in `floated` floated and the filter `ab` of `slot`
    /// activated.
    fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        p: &Probe<'_>,
        (slot, ab, cap): (u16, &Ability<'_>, u8),
        floated: &[At],
    ) -> Result<Self, StepError> {
        let mut to = Self {
            s: Supply::of([0; unit::CELLS]),
            added: [0; unit::CELLS],
        };
        let without = (skipped(p, (slot, cap), floated), p.bar.lost.as_ref());
        try_potential_into_without_life(cx, p.seat, without, life_cost(ab), &mut to.s)?;
        let prog = cx.env.derive.prog;
        for &(fs, fi) in floated {
            if let Some(xab) = ability_of(cx.g, &*cx.d, prog, fs, fi) {
                let src = (chosen_ty(cx, fs), mana::slot_is_snow(&*cx.d, fs));
                merge_all(cx, &mut to.s.cells, &xab, p.seat, src);
            }
        }
        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
        merge_all(cx, &mut to.added, ab, p.seat, src);
        Ok(to)
    }

    /// Whether the total is paid when the cost took `take` units from each cell
    /// of `pool`.
    fn pays(&self, p: &Probe<'_>, pool: &[u32; unit::CELLS], take: &[u16; unit::CELLS]) -> bool {
        let mut s = self.s;
        for (c, &t) in pool.iter().zip(take) {
            let key = unit::key_of(*c);
            if let Some(cell) = s
                .cells
                .iter_mut()
                .find(|e| unit::count(**e) > 0 && unit::key_of(**e) == key)
            {
                let left = unit::count(*cell).saturating_sub(t);
                *cell = u32::from(key) | u32::from(left) << 16;
            }
        }
        let added = self.added.iter().filter(|&&w| unit::count(w) > 0);
        added.for_each(|&w| mana::merge(&mut s.cells, w));
        mana::pays(&s, p.total, p.admit)
    }
}

/// The units the cost of filter `ab` takes from `pool` (own units admitted by
/// `admit`) so that the state after it pays the locked total, or `None` when
/// no way does (CR 601.2g, 605.3a): what [`mana::plan`] takes when that
/// works, else, for a cost of one or two generic units over unrestricted
/// mana, the first way (cells in order, the coloured part as planned) that
/// does, so the units spent are the ones the total needs least.
fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: &Probe<'_>,
    (slot, ab, cap): (u16, &Ability<'_>, u8),
    (pool, admit): (&[u32; unit::CELLS], u128),
    (floated, n): (&[At; DEPTH], usize),
) -> Result<Option<[u16; unit::CELLS]>, StepError> {
    let Some(base) = mana::plan(pool, &ab.cost, admit) else {
        return Ok(None);
    };
    let floated = floated.get(..n).unwrap_or(&[]);
    let after = After::of(cx, p, (slot, ab, cap), floated)?;
    if after.pays(p, pool, &base) {
        return Ok(Some(base));
    }
    let g = usize::from(ab.cost.get(GENERIC).copied().unwrap_or(0));
    if !(1..=DEPTH).contains(&g)
        || ab.cost.get(SNOW).copied().unwrap_or(0) != 0
        || pool
            .iter()
            .any(|&c| unit::count(c) > 0 && unit::class(unit::key_of(c)) != 0)
    {
        return Ok(None);
    }
    let mut colour: Pips = ab.cost;
    colour[GENERIC] = 0;
    let Some(fixed) = mana::plan(pool, &colour, admit) else {
        return Ok(None);
    };
    let left = |i: usize, t: &[u16; unit::CELLS]| {
        let have = pool.get(i).map_or(0, |&c| unit::count(c));
        have.saturating_sub(t.get(i).copied().unwrap_or(0))
    };
    for i in 0..unit::CELLS {
        let mut one = fixed;
        let Some(x) = one.get_mut(i).filter(|_| left(i, &fixed) > 0) else {
            continue;
        };
        *x += 1;
        if g == 1 {
            if after.pays(p, pool, &one) {
                return Ok(Some(one));
            }
            continue;
        }
        for j in i..unit::CELLS {
            let mut two = one;
            let Some(y) = two.get_mut(j).filter(|_| left(j, &one) > 0) else {
                continue;
            };
            *y += 1;
            if after.pays(p, pool, &two) {
                return Ok(Some(two));
            }
        }
    }
    Ok(None)
}

/// The units mana ability `ab`'s cost takes from the pool when it is paid
/// inside the payment of frame `parent` (CR 601.2g, 605.3a): [`way`] over the
/// parent's locked total, else what [`mana::plan`] takes; `None` when the pool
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
    let p = Probe {
        seat,
        total: &total,
        admit: crate::control::admit::admit(cx, parent)?,
        bar: &bar,
        plains: [(0, 0); CANDS],
        n_plains: 0,
    };
    let cap = if coupled::shaped(ab) {
        coupled_ready(cx, seat, slot, ab)
    } else {
        0
    };
    let none = [(0u16, 0u8); DEPTH];
    let w = way(cx, &p, (slot, ab, cap), (&cells, admit), (&none, 0))?;
    Ok(Some(w.unwrap_or(base)))
}
