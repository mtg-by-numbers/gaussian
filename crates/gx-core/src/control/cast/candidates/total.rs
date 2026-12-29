//! Target-word total-property caps (`Program::target_totals`; CR 601.2c, 115.1,
//! 107.1b, 608.2b), and targets that are the same or different in one of them (CR 201.2b). Both are
//! recomputed from chosen targets; no bytes stored.

use gx_prog::spell::{Spell, Target, TargetTotal, TotalCap, TotalProp};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, View, ViewId};

use super::feasible::joint::listed_uncapped;
use super::{ascending, named_slots, upto};
use crate::control::activate::SLOT_WORDS;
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

/// Whether an object with the value `x` of the characteristic of `row` may stand beside the targets of
/// `t` before `lim` ([`agree`]).
fn beside<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    t: &[u32; 8],
    (row, lim): (&TargetTotal, usize),
    x: i32,
) -> bool {
    if !matches!(row.cap, TotalCap::Apart | TotalCap::Alike) {
        return true;
    }
    (t.iter().enumerate().take(lim.min(8)))
        .filter(|&(k, &o)| row.mask >> k & 1 != 0 && o != crate::exec::UNCHOSEN)
        .all(|(_, &o)| agree(row.prop, row.cap, prop_ref(g, v, o, row.prop), x))
}

/// Whether the targets of `t` that `row` names keep to it (CR 601.2c, 608.2b).
fn keeps<G: GameStore>(g: &mut G, v: &View<'_>, t: &[u32; 8], row: &TargetTotal, cap: i32) -> bool {
    let each = |(k, &o): (usize, &u32)| {
        row.mask >> k & 1 == 0 || o == crate::exec::UNCHOSEN || {
            let x = prop_ref(g, v, o, row.prop);
            beside(g, v, t, (row, k), x)
        }
    };
    t.iter().enumerate().all(each) && sum_of(g, v, t, row, 8) <= cap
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
    t: &[u32; 8],
    row: &TargetTotal,
    lim: usize,
) -> i32 {
    if matches!(row.cap, TotalCap::Apart | TotalCap::Alike) {
        return 0;
    }
    t.iter()
        .enumerate()
        .take(lim.min(8))
        .filter(|&(k, &o)| row.mask >> k & 1 != 0 && o != crate::exec::UNCHOSEN)
        .fold(0i32, |s, (_, &o)| {
            s.saturating_add(prop_ref(g, v, o, row.prop))
        })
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
            if !keeps(cx.g, &v, &chosen, row, cap) {
                return Ok(false);
            }
            continue;
        };
        let add = prop_ref(cx.g, &v, obj, row.prop);
        if sum_of(cx.g, &v, &chosen, row, lim).saturating_add(add) > cap
            || !beside(cx.g, &v, &chosen, (row, lim), add)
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
        if hit != 0 && !keeps(cx.g, &v, targets, &sub, cap) {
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
            let rem = cap_of(cx.g, me, row.cap).saturating_sub(sum_of(cx.g, &v, &chosen, row, i));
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
                x > rem || !beside(cx.g, &v, &chosen, (&row, i), x)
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
