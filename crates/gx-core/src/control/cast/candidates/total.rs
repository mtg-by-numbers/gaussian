//! Target-word total-property caps (`Program::target_totals`; CR 601.2c, 115.1,
//! 107.1b, 608.2b), and targets that are the same or different in one of them (CR 201.2b). Both are
//! recomputed from chosen targets; no bytes stored. A row that names the place of a run word (`cast::run`) is about
//! that word's picks: [`run_bars`] asks it as one is listed, [`run_takes`] as it is written and [`run_keeps`] as the
//! spell or ability resolves.

use gx_prog::spell::{Spell, Target, TargetTotal, TotalCap, TotalProp};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, View, ViewId};

use super::feasible::joint::listed_uncapped;
use super::{ascending, named_slots, upto};
use crate::control::activate::SLOT_WORDS;
use crate::control::cast::costmods::taxed::{Set, holds};
use crate::control::cast::run::Run;
use crate::control::{Ctx, GameStore, StepError, cast};
use crate::legal::operand::OBJECT_BASE;

fn stack_routine<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> Option<(ObjRef, u16)> {
    let r = upto::routine_of(cx, me)?;
    if cx.env.derive.prog.target_totals(r).is_empty() {
        return None;
    }
    let inc = cx.g.regions().slots.get(usize::from(me))?.incarnation;
    let o = ObjRef {
        slot: me,
        incarnation: inc,
    };
    Some((o, r))
}

/// Whether target `i` of stack object `me` has a [`TargetTotal`] cap.
#[inline]
pub(crate) fn has_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    i: usize,
) -> bool {
    cx.env.target_totals
        && i < 8
        && stack_routine(cx, me).is_some_and(|(_, r)| {
            cx.env
                .derive
                .prog
                .target_totals(r)
                .iter()
                .any(|row| row.mask >> i & 1 != 0)
        })
}

/// Upper bound of `cap` on stack slot `slot` (CR 107.3a, 107.3m); none for targets that are compared.
fn cap_of<G: GameStore>(g: &mut G, slot: u16, cap: TotalCap) -> i32 {
    use gx_state::event::push_ability::ACTIVATED;
    match cap {
        TotalCap::Fixed(n) => i32::from(n),
        TotalCap::CastX => g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
            if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 {
                (s.counters_1 & 0xFFFF) as i32
            } else {
                i32::from(s.cast_x)
            }
        }),
        TotalCap::Apart | TotalCap::Alike => i32::MAX,
    }
}

/// Whether two objects with the values `a` and `b` of `prop` may both be targets of a word that asks
/// `cap` of them (CR 601.2c). Names are different only if each object has one (CR 201.2b).
fn agree(prop: TotalProp, cap: TotalCap, a: i32, b: i32) -> bool {
    match cap {
        TotalCap::Fixed(_) | TotalCap::CastX => true,
        TotalCap::Alike => a == b,
        TotalCap::Apart if prop == TotalProp::Name => {
            a != 0 && b != 0 && !gx_prog::table::name::shares(a as u32, b as u32)
        }
        TotalCap::Apart => a != b,
    }
}

/// The targets at the places of `t` before `lim` that `row` names.
fn placed(t: &[u32; 8], row: &TargetTotal, lim: usize) -> impl Iterator<Item = u32> + Clone {
    let mask = row.mask;
    (t.iter().enumerate().take(lim.min(8)))
        .filter(move |&(k, _)| mask >> k & 1 != 0)
        .map(|(_, &o)| o)
}

/// Whether an object with the value `x` of the characteristic of `row` may stand beside the targets
/// `those` ([`agree`]).
fn beside<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    row: &TargetTotal,
    those: impl Iterator<Item = u32>,
    x: i32,
) -> bool {
    matches!(row.cap, TotalCap::Fixed(_) | TotalCap::CastX)
        || those
            .filter(|&o| o != crate::exec::UNCHOSEN)
            .all(|o| agree(row.prop, row.cap, prop_ref(g, v, o, row.prop), x))
}

/// Whether the targets `those` of `row` keep to it and to `cap` (CR 601.2c, 608.2b).
fn keeps<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    row: &TargetTotal,
    those: impl Iterator<Item = u32> + Clone,
    cap: i32,
) -> bool {
    let each = |(k, o): (usize, u32)| {
        o == crate::exec::UNCHOSEN || {
            let x = prop_ref(g, v, o, row.prop);
            beside(g, v, row, those.clone().take(k), x)
        }
    };
    those.clone().enumerate().all(each) && sum_of(g, v, row, those) <= cap
}

fn prop_at(v: &View<'_>, si: usize, prop: TotalProp) -> i32 {
    gx_view::chars::get(v, si).map_or(0, |e| match prop {
        TotalProp::ManaValue => i32::from(e.mana_value),
        TotalProp::Power => i32::from(e.power),
        TotalProp::Toughness => i32::from(e.toughness),
        TotalProp::Name => e.name as i32,
        TotalProp::Controller => i32::from(e.controller()),
    })
}

fn prop_ref<G: GameStore>(g: &mut G, v: &View<'_>, obj: u32, prop: TotalProp) -> i32 {
    if obj < crate::exec::SEAT_LIMIT || obj == crate::exec::UNCHOSEN {
        return 0;
    }
    gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(obj))
        .map_or(0, |si| prop_at(v, usize::from(si), prop))
}

fn sum_of<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    row: &TargetTotal,
    those: impl Iterator<Item = u32>,
) -> i32 {
    if matches!(row.cap, TotalCap::Apart | TotalCap::Alike) {
        return 0;
    }
    those.fold(0i32, |s, o| s.saturating_add(prop_ref(g, v, o, row.prop)))
}

#[cold]
#[inline(never)]
fn check_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, r): (ObjRef, u16),
    (bit, add_v): (Option<usize>, Option<u32>),
) -> Result<bool, StepError> {
    let totals = cx.env.derive.prog.target_totals(r);
    if bit.is_some_and(|i| !totals.iter().any(|row| row.mask >> i & 1 != 0)) {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let lim = bit.unwrap_or(8);
    let chosen = cast::targets_of(cx.g, o, lim);
    let v = cx.d.view();
    for row in totals {
        if bit.is_some_and(|i| row.mask >> i & 1 == 0) {
            continue;
        }
        let cap = cap_of(cx.g, o.slot, row.cap);
        let Some(obj) = add_v else {
            if !keeps(cx.g, &v, row, placed(&chosen, row, 8), cap) {
                return Ok(false);
            }
            continue;
        };
        let add = prop_ref(cx.g, &v, obj, row.prop);
        let those = || placed(&chosen, row, lim);
        if sum_of(cx.g, &v, row, those()).saturating_add(add) > cap
            || !beside(cx.g, &v, row, those(), add)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `DONE` may be offered or answered at target `i` (CR 601.2c).
#[inline]
pub(crate) fn allows_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    i: usize,
) -> Result<bool, StepError> {
    if !cx.env.target_totals {
        return Ok(true);
    }
    match (i < 8).then(|| stack_routine(cx, me)).flatten() {
        Some(sr) => check_cold(cx, sr, (Some(i), None)),
        None => Ok(true),
    }
}

/// Checks `target_totals` for picking `v` at `i` (CR 601.2c) or all targets (CR 601.2e).
#[inline]
pub(crate) fn within_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    routine: u16,
    pick: Option<(usize, u32)>,
) -> Result<bool, StepError> {
    if !cx.env.target_totals
        || pick.is_some_and(|(i, _)| i >= 8)
        || cx.env.derive.prog.target_totals(routine).is_empty()
    {
        return Ok(true);
    }
    check_cold(cx, (o, routine), (pick.map(|p| p.0), pick.map(|p| p.1)))
}

/// [`within_cap`] for a spell lookup that may be `None` or spliced.
#[inline]
pub(crate) fn within_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: Option<&Spell<'_>>,
    (i, v): (usize, u32),
) -> Result<bool, StepError> {
    match spell {
        Some(s) if cx.env.target_totals && i < s.targets.len() => {
            within_cap(cx, o, s.routine, Some((i, v)))
        }
        _ => Ok(true),
    }
}

/// CR 608.2b: rechecks every [`TargetTotal`] over still-live targets on resolve.
#[inline]
pub(crate) fn recheck_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, r): (ObjRef, u16),
    targets: &[u32; 8],
    mut live_mask: u8,
    (dead, live): (&mut u8, &mut usize),
) -> Result<(), StepError> {
    if !cx.env.target_totals {
        return Ok(());
    }
    let totals = cx.env.derive.prog.target_totals(r);
    if live_mask == 0 || totals.is_empty() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    for row in totals {
        let hit = row.mask & live_mask;
        let sub = TargetTotal { mask: hit, ..*row };
        let cap = cap_of(cx.g, o.slot, row.cap);
        if hit != 0 && !keeps(cx.g, &v, &sub, placed(targets, &sub, 8), cap) {
            *dead |= hit;
            *live = live.saturating_sub(hit.count_ones() as usize);
            live_mask &= !hit;
        }
    }
    Ok(())
}

/// [`listed_uncapped`] filtered by every [`TargetTotal`] covering target `i`.
#[cold]
#[inline(never)]
pub(crate) fn listed_capped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let Some(spec) = specs.get(i) else {
        return Ok(());
    };
    let Some((o, r)) = stack_routine(cx, me) else {
        return listed_uncapped(cx, (specs, i), (me, lookahead), by_source, each);
    };
    cx.pull(ViewId::Chars)?;
    let chosen = cast::targets_of(cx.g, o, i);
    let none = TargetTotal {
        mask: 0,
        prop: TotalProp::ManaValue,
        cap: TotalCap::Fixed(0),
    };
    let (mut rems, mut n, mut no_seats) = ([(none, 0i32); 8], 0usize, false);
    for row in cx.env.derive.prog.target_totals(r) {
        if row.mask >> i & 1 != 0
            && let Some(dst) = rems.get_mut(n)
        {
            let v = cx.d.view();
            let rem = cap_of(cx.g, me, row.cap).saturating_sub(sum_of(
                cx.g,
                &v,
                row,
                placed(&chosen, row, i),
            ));
            *dst = (*row, rem);
            n += 1;
            no_seats |= rem < 0;
        }
    }
    let active = rems.get(..n).unwrap_or(&[]);
    let mut blocked = [0u32; SLOT_WORDS];
    if spec.zones != 0 && !active.is_empty() {
        let layout = cx.layout_seats();
        let slots = named_slots(cx, spec.zones, layout);
        let v = cx.d.view();
        for si in ascending(slots) {
            let out = active.iter().any(|&(row, rem)| {
                let x = prop_at(&v, usize::from(si), row.prop);
                x > rem || !beside(cx.g, &v, &row, placed(&chosen, &row, i), x)
            });
            if out && let Some(w) = blocked.get_mut(usize::from(si) / 32) {
                *w |= 1 << (si % 32);
            }
        }
    }
    listed_uncapped(cx, (specs, i), (me, lookahead), by_source, |c| {
        let over = c.checked_sub(OBJECT_BASE).map_or(no_seats, |si| {
            blocked
                .get(si as usize / 32)
                .is_some_and(|w| w >> (si % 32) & 1 != 0)
        });
        over || each(c)
    })
}

/// The candidates of pick `i` of `run` of stack object `o` that the word's row leaves out (CR 601.2c); `None` for a word
/// with no row, after one bool test in a program with no such word. Of a cast each must stand beside the picks before it.
/// With new targets only the final set counts (CR 115.7e): one is left out when no answer of the picks after it brings
/// the set within the row ([`completes`]). And whether the pick may keep a target that is no longer legal, for nothing:
/// the picks after it can still bring the set within the row.
pub(crate) fn run_bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    spec: &Target,
    by_source: (u8, u32),
) -> Result<(Option<Set>, bool), StepError> {
    let Some(row) = run_row(cx, o.slot, run.place) else {
        return Ok((None, true));
    };
    let mut bars = Some([0u32; SLOT_WORDS]);
    super::candidates(cx, spec, o.slot, by_source, |c| {
        put(&mut bars, c, true);
        true
    })?;
    let (mut ts, n) = cast::targets_run(cx.g, o);
    let those = ts.get(run.start..i).unwrap_or(&[]);
    let later = ts.get(i + 1..run.total.min(n)).filter(|_| run.keep);
    // Of the picks to come `need` must end on a candidate; one whose target is no longer legal may keep it, for nothing,
    // or change too (`free`).
    let (mut need, mut free) = (0usize, 0usize);
    if !run.keep && !run.open && !gx_state::mutant::on("run-exact-bars-ignore-need") {
        need = run.total.saturating_sub(i + 1);
    }
    for &t in later
        .unwrap_or(&[])
        .iter()
        .filter(|&&t| t != crate::exec::UNCHOSEN)
    {
        let legal = cast::code_of(cx.g, t).is_some_and(|c| holds(&bars, c));
        let must = legal || those.contains(&t);
        need += usize::from(must);
        free += usize::from(!must);
    }
    // CR 608.2b, 115.7d: of the picks before it one kept that is no legal target counts for nothing.
    // Those that stand move to the front of the run.
    let mut stood = run.start;
    for e in run.start..i {
        // Engine point (CR 601.2c): wrong, of the picks before it only the first 32 are asked.
        if e - run.start >= 32 && gx_state::mutant::on("run-total-reads-thirty-two") {
            break;
        }
        let Some(&t) = ts.get(e) else { break };
        let legal = !run.keep
            || gx_state::mutant::on("illegal-kept-target-counts")
            || cast::code_of(cx.g, t).is_some_and(|c| holds(&bars, c));
        if let Some(to) = ts.get_mut(stood).filter(|_| legal) {
            *to = t;
            stood += 1;
        }
    }
    let those = ts.get(run.start..stood).unwrap_or(&[]);
    // Engine point (CR 115.7e): wrong, a new target is asked beside the earlier ones alone.
    if gx_state::mutant::on("new-target-breaks-the-rest") {
        (need, free) = (0, 0);
    }
    // Engine point (CR 115.7d, 115.7e): wrong, a later pick whose target is no longer legal is never changed for the total.
    if gx_state::mutant::on("freed-pick-lowers-no-total") {
        free = 0;
    }
    cx.pull(ViewId::Chars)?;
    let mut had = Some([0u32; SLOT_WORDS]);
    for &t in those {
        put(&mut had, cast::code_of(cx.g, t).unwrap_or(0), true);
    }
    let v = cx.d.view();
    let rem = left(cx.g, &v, o, &row, those);
    let slots = SLOT_WORDS as u32 * 32;
    // The candidates that no pick before this one has and that stand beside those.
    let mut open = Some([0u32; SLOT_WORDS]);
    for c in (OBJECT_BASE..OBJECT_BASE + slots).filter(|&c| holds(&bars, c)) {
        let x = prop_at(&v, (c - OBJECT_BASE) as usize, row.prop);
        if !holds(&had, c) && beside(cx.g, &v, &row, those.iter().copied(), x) {
            put(&mut open, c, true);
        }
    }
    let value = |c: u32| prop_at(&v, (c - OBJECT_BASE) as usize, row.prop);
    let pool = || (OBJECT_BASE..OBJECT_BASE + slots).filter(|&c| holds(&open, c));
    let rest = |x: Option<i32>| completes(row.cap, pool().map(value), x, (need, free, rem));
    for c in pool().filter(|&c| rest(Some(value(c)))) {
        put(&mut bars, c, false);
    }
    Ok((bars, rest(None)))
}

/// The most picks that the `TargetTotal` row covering place `i` of `spell` can fill
/// (CR 601.2c, 107.3a), capped at `places`; `None` when place `i` carries no comparison row.
#[cold]
#[inline(never)]
pub(crate) fn max_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (spell, i): (&Spell<'_>, usize),
    at: (u16, u8, u32),
    places: usize,
) -> Result<Option<usize>, StepError> {
    if !cx.env.target_totals || i >= 8 || gx_state::mutant::on("x-count-ignores-total") {
        return Ok(None);
    }
    let Some(row) = cx
        .env
        .derive
        .prog
        .target_totals(spell.routine)
        .iter()
        .find(|row| row.mask >> i & 1 != 0)
        .copied()
    else {
        return Ok(None);
    };
    if !matches!(row.cap, TotalCap::Alike | TotalCap::Apart) {
        return Ok(None);
    }
    let Some(spec) = spell.targets.get(i) else {
        return Ok(Some(0));
    };
    let mut set = Some([0u32; SLOT_WORDS]);
    super::candidates(cx, spec, at.0, (at.1, at.2), |c| {
        put(&mut set, c, true);
        true
    })?;
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let slots = SLOT_WORDS as u32 * 32;
    let pool = || (OBJECT_BASE..OBJECT_BASE + slots).filter(|&c| holds(&set, c));
    let val = |c: u32| prop_at(&v, (c - OBJECT_BASE) as usize, row.prop);
    let have = match row.cap {
        TotalCap::Alike => pool()
            .map(|c| {
                let x = val(c);
                pool().filter(|&d| val(d) == x).count()
            })
            .max()
            .unwrap_or(0),
        TotalCap::Apart => pool()
            .filter(|&c| {
                let x = val(c);
                (row.prop != TotalProp::Name || x != 0)
                    && !pool()
                        .take_while(|&d| d < c)
                        .any(|d| !agree(row.prop, TotalCap::Apart, val(d), x))
            })
            .count(),
        _ => 0,
    };
    Ok(Some(have.min(places)))
}

/// Puts the candidate `c` into `set`, or takes it out.
fn put(set: &mut Option<Set>, c: u32, on: bool) {
    let slot = c.wrapping_sub(OBJECT_BASE) as usize;
    if let Some(w) = set.as_mut().and_then(|s| s.get_mut(slot / 32)) {
        *w = *w & !(1 << (slot % 32)) | u32::from(on) << (slot % 32);
    }
}

/// Whether a pick with the value `x` leaves `need` more picks an answer that keeps to `cap`, out of the values `pool` of
/// the candidates (its own is one), with `rem` left of the total: the least that so many of them can come to (CR 115.7e),
/// with up to `free` more of them where a value below 0 lowers it. `None`: the pick adds nothing to a total.
fn completes(
    cap: TotalCap,
    pool: impl Iterator<Item = i32> + Clone,
    x: Option<i32>,
    (need, free, rem): (usize, usize, i32),
) -> bool {
    let compared = matches!(cap, TotalCap::Apart | TotalCap::Alike);
    if compared && x.is_none() {
        return true;
    }
    let (mut more, mut free, mut sum, mut last) = (need, free, x.unwrap_or(0), None);
    while more > 0 || !compared && free > 0 {
        let above = pool.clone().filter(|&y| last.is_none_or(|l| y > l));
        let next = match cap {
            TotalCap::Alike => above.filter(|&y| Some(y) == x).min(),
            _ => above.min(),
        };
        let Some(y) = next.filter(|&y| more > 0 || y < 0) else {
            break;
        };
        let many = pool.clone().filter(|&z| z == y).count() - usize::from(Some(y) == x);
        let take = match cap {
            TotalCap::Apart => usize::from(Some(y) != x),
            _ if y < 0 => many.min(more + free),
            _ => many.min(more),
        };
        sum = sum.saturating_add(y.saturating_mul(take as i32));
        free -= take.saturating_sub(more);
        more = more.saturating_sub(take);
        last = Some(y);
    }
    more == 0 && (compared || sum <= rem)
}

/// Whether the object `add` may be pick `i` of `run` of `o`, as it is cast, beside the picks before it (CR 601.2c).
pub(crate) fn run_takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, run, i): (ObjRef, &Run, usize),
    add: u32,
) -> Result<bool, StepError> {
    let Some(row) = run_row(cx, o.slot, run.place) else {
        return Ok(true);
    };
    let (ts, _) = cast::targets_run(cx.g, o);
    let those = ts.get(run.start..i).unwrap_or(&[]);
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let x = prop_ref(cx.g, &v, add, row.prop);
    Ok(x <= left(cx.g, &v, o, &row, those) && beside(cx.g, &v, &row, those.iter().copied(), x))
}

/// What the total of `row` leaves for one more target of `o` beside `those`.
fn left<G: GameStore>(g: &mut G, v: &View<'_>, o: ObjRef, row: &TargetTotal, those: &[u32]) -> i32 {
    let sum = sum_of(g, v, row, those.iter().copied());
    cap_of(g, o.slot, row.cap).saturating_sub(sum)
}

/// Whether the picks of the run word at `place` of `o` are summed or compared.
pub(crate) fn run_asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, place): (ObjRef, usize),
) -> bool {
    run_row(cx, o.slot, place).is_some()
}

/// The row that names the run word at `place` of stack object `me`.
#[inline]
fn run_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    place: usize,
) -> Option<TargetTotal> {
    // Engine point (CR 601.2c, 608.2b): wrong, the picks past the places are never summed or compared.
    if !cx.env.target_totals || gx_state::mutant::on("run-total-not-asked") {
        return None;
    }
    let (_, r) = stack_routine(cx, me)?;
    let rows = cx.env.derive.prog.target_totals(r);
    rows.iter().find(|row| row.mask >> place & 1 != 0).copied()
}

/// CR 608.2b: whether `those`, the picks of the run word at `place` of `o` that are still legal, keep to its row. If
/// they do not, each of them is an illegal target.
pub(crate) fn run_keeps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, place): (ObjRef, usize),
    those: &[u32],
) -> Result<bool, StepError> {
    let Some(row) = run_row(cx, o.slot, place) else {
        return Ok(true);
    };
    // Engine point (CR 608.2b): wrong, the total is not asked again as the spell resolves.
    if gx_state::mutant::on("run-total-not-rechecked") {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let cap = cap_of(cx.g, o.slot, row.cap);
    Ok(keeps(cx.g, &v, &row, those.iter().copied(), cap))
}
