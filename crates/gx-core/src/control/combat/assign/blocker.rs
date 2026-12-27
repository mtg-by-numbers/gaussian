//! `gx-core::control::combat::assign::blocker`: blocker damage division
//! (CR 510.1d) and banding's assigner override (CR 702.22j, 702.22k).
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_state::event::emit::combat_role;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d10_combat::Combatant;

use super::super::{self as cb, damage, kw};
use super::{Ask, DIVISION_MAX, Division, Over, Walk, bounds, chosen};
use crate::control::step::stage;
use crate::control::{Ctx, GameStore, StepError};
use crate::exec;

/// CR 702.22j: defending player assigns when blocked by a banding creature.
pub(super) fn attacker_assigner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    ctrl: u8,
) -> u8 {
    band_assigner(cx, i, ctrl, false)
}

/// CR 702.22j, 702.22k: if the opposite side of a block pair has banding, its
/// controller chooses how this combatant's combat damage is assigned.
fn band_assigner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    ctrl: u8,
    blocker_side: bool,
) -> u8 {
    let off = if blocker_side {
        gx_state::mutant::on("banding-blocker-assign-ignored")
    } else {
        gx_state::mutant::on("banding-attacker-assign-ignored")
    };
    if !off {
        for p in 0..cb::n_pairs(cx.g) {
            let other = if blocker_side {
                damage::pair_attacker(cx, p, i)
            } else {
                damage::pair_blocker(cx, p, i)
            };
            if let Some((u, _)) = other
                && u.any(kw::BANDING)
            {
                return u.controller;
            }
        }
    }
    ctrl
}

fn power_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &cb::Unit,
) -> u32 {
    if gx_state::mutant::on("toughness-damage-blocker-by-power") {
        u.power.max(0) as u32
    } else {
        damage::dealt(cx, u)
    }
}

/// Walks blocker row `i` (`c`) for step `step` (CR 510.1d, 702.22k).
pub(in super::super) fn blocker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (i, c): (usize, &Combatant),
    mut k: usize,
    step: u8,
    put: bool,
) -> Result<Walk, StepError> {
    let Some(u) = damage::unit_of(cx, c.obj) else {
        return Ok(Walk::Done(k));
    };
    let power = power_of(cx, &u);
    let m = if power > 0 && damage::deals(c, &u, step) {
        damage::live_attackers(cx, i)
    } else {
        0
    };
    if m == 0 {
        return Ok(Walk::Done(k));
    }
    let (deathtouch, seat) = (
        u.any(kw::DEATHTOUCH),
        band_assigner(cx, i, u.controller, true),
    );
    let base = cb::n_pairs(cx.g) + cb::n_rows(cx.g);
    let (mut left, mut seen) = (power, 0);
    for p in 0..cb::n_pairs(cx.g) {
        let Some((a, obj)) = damage::pair_attacker(cx, p, i) else {
            continue;
        };
        seen += 1;
        let rest = (a.toughness.max(0) as u32).saturating_sub(u32::from(a.damage));
        let lethal = if deathtouch { rest.min(1) } else { rest };
        let (lo, hi, default) = bounds(left, lethal, seen == m, false);
        let slot = base + p;
        let n = match chosen(cx, at, slot) {
            Some(v) => v.clamp(lo, hi),
            None if lo == hi => lo,
            None => {
                return Ok(Walk::Ask(Ask {
                    slot,
                    row: i,
                    walker: false,
                    as_unblocked: false,
                    blocker: true,
                    lo,
                    hi,
                    default,
                    seat,
                }));
            }
        };
        if put && n > 0 {
            stage(cx, k, exec::damage(c.obj, obj, n, true))?;
            k += 1;
        }
        left -= n;
    }
    Ok(Walk::Done(k))
}

/// First open blocker amount of the damage frame at `at` (CR 510.1d).
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    step: u8,
) -> Result<Option<Ask>, StepError> {
    for i in 0..cb::n_rows(cx.g) {
        if let Some(c) = cb::row(cx.g, i)
            && cb::is(cx.g, &c, combat_role::BLOCKER)
            && let Walk::Ask(a) = blocker(cx, at, (i, &c), 0, step, false)?
        {
            return Ok(Some(a));
        }
    }
    Ok(None)
}

/// Visits every open blocker division answered by `seat` (every seat's when
/// `None`).
pub(super) fn open_divisions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    step: u8,
    seat: Option<u8>,
    visit: &mut impl FnMut(Division),
) {
    for i in 0..cb::n_rows(cx.g) {
        if let Some(c) = cb::row(cx.g, i)
            && cb::is(cx.g, &c, combat_role::BLOCKER)
            && let Ok(Walk::Ask(a)) = blocker(cx, dest, (i, &c), 0, step, false)
            && seat.is_none_or(|s| a.seat == s)
            && let Some(dv) = division_of(cx, dest, &a)
        {
            visit(dv);
        }
    }
}

/// The [`Division`] of an open blocker damage amount `a` (CR 510.1d, 702.22k).
pub(super) fn division_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    a: &Ask,
) -> Option<Division> {
    let c = cb::row(cx.g, a.row)?;
    let u = damage::unit_of(cx, c.obj)?;
    let (deathtouch, base) = (u.any(kw::DEATHTOUCH), cb::n_pairs(cx.g) + cb::n_rows(cx.g));
    let (mut blockers, mut lethal, mut picks) =
        ([0; DIVISION_MAX], [0; DIVISION_MAX], [None; DIVISION_MAX]);
    let (mut n, mut current) = (0, 0);
    for p in 0..cb::n_pairs(cx.g) {
        let Some((att, obj)) = damage::pair_attacker(cx, p, a.row) else {
            continue;
        };
        let slot = base + p;
        let rest = (att.toughness.max(0) as u32).saturating_sub(u32::from(att.damage));
        *blockers.get_mut(n)? = obj;
        *lethal.get_mut(n)? = if deathtouch { rest.min(1) } else { rest };
        *picks.get_mut(n)? = chosen(cx, dest, slot);
        if slot == a.slot {
            current = n;
        }
        n += 1;
    }
    Some(Division {
        attacker: c.obj,
        total: power_of(cx, &u),
        n,
        blockers,
        lethal,
        chosen: picks,
        current,
        lo: a.lo,
        hi: a.hi,
        assigner: a.seat,
        over: Over::None,
        walker: None,
    })
}
