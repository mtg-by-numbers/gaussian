//! Attacks and blocks of the `heuristic` baseline (CR 508, 509).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`].
//!
//! Attackers and blockers are posed one creature at a time (D16), so each
//! call here names one declaration or `done`.

use gx_compile::layout::types::CREATURE;
use gx_core::legal::class;
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;

use super::{Memory, first, object, tie};
use crate::Ctx;

/// Combat rows the block memory covers.
const ROWS: u32 = 64;

/// The creature's power (0 when the seat cannot read it).
fn power(o: Option<Object>) -> i32 {
    o.map_or(0, |o| i32::from(o.power))
}

/// Whether `o` is a creature on the battlefield that `seat` controls.
fn mine(o: &Object, seat: u8) -> bool {
    o.place == Place::Battlefield && o.controller == seat && o.types & CREATURE != 0
}

/// Attack declaration: attack the opponent with the lowest life; attack with
/// a creature when no untapped creature of that opponent can block it and
/// survive or none can block it and kill it, or when the attackers' total power is lethal for that opponent
/// (CR 508.1, 119.1). Else `done`.
pub(super) fn attack(v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    let seats = u8::try_from(v.seats()).unwrap_or(u8::MAX);
    let life = |r: u8| {
        let f = v.seat_facts(r);
        (!f.left
            && o.iter()
                .any(|a| a.class == class::ATTACK && a.target == Named::Seat(r)))
        .then_some(f.life)
    };
    let done = first(p, class::DONE);
    let Some(low) = (1..seats).filter_map(life).min() else {
        return done;
    };
    let ties = (1..seats).filter(|&r| life(r) == Some(low)).count();
    let t = (1..seats)
        .filter(|&r| life(r) == Some(low))
        .nth(tie(cx, ties));
    let t = t?;
    // The power already declared plus the power still listed at `t`.
    let declared: i32 = v
        .objects()
        .filter(|b| mine(b, 0) && b.status & status::ATTACKING != 0)
        .map(|b| i32::from(b.power))
        .sum();
    let listed: i32 = o
        .iter()
        .filter(|a| a.class == class::ATTACK && a.target == Named::Seat(t))
        .map(|a| power(object(v, a.subject)))
        .sum();
    let lethal = declared + listed >= low;
    let pick = o.iter().position(|a| {
        a.class == class::ATTACK
            && a.target == Named::Seat(t)
            && (lethal || object(v, a.subject).is_some_and(|b| safe(v, &b, t)))
    });
    pick.or(done)
}

/// Whether attacker `a` is safe from seat `t`: no untapped creature of `t`
/// could block it and survive, or none could block it and kill it (CR 509.1,
/// 120.3).
pub(super) fn safe(v: &SeatView<'_>, a: &Object, t: u8) -> bool {
    let blockers = || {
        v.objects()
            .filter(|b| mine(b, t) && b.status & (status::TAPPED | status::PHASED_OUT) == 0)
    };
    !blockers().any(|b| b.toughness > a.power) || !blockers().any(|b| b.power >= a.toughness)
}

/// How many of the strongest attackers the lethal sum counts at most.
const TOP: usize = 8;

/// Block declaration (CR 509.1, 120.3, 119.1): block with a creature that
/// survives and kills every attacking creature of the opponents; otherwise,
/// only while the damage still unblocked is lethal, block with the weakest
/// creature. Else `done`.
///
/// The seat view does not say which creature a combat row is (rows follow
/// slot order, which a view does not show), so a block is judged against the
/// whole attacking force, and the unblocked damage is bounded by the
/// strongest attackers, as many as there are open rows.
pub(super) fn block(m: &mut Memory, v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    if m.block_turn != v.turn() {
        m.block_turn = v.turn();
        m.blocked = 0;
    }
    let row_of = |a: &gx_encode::view::Act| u32::try_from(a.value).ok().filter(|&r| r < ROWS);
    let open = |a: &gx_encode::view::Act| {
        a.class == class::BLOCK && row_of(a).is_some_and(|r| m.blocked >> r & 1 == 0)
    };
    let rows = o
        .iter()
        .filter(|a| open(a))
        .filter_map(|a| row_of(&a))
        .fold(0u64, |acc, r| acc | 1 << r);
    // The attacking force: the strongest powers, the greatest toughness.
    let mut tops = [0i32; TOP];
    let mut max_t = 0i32;
    for b in v
        .objects()
        .filter(|b| b.place == Place::Battlefield && b.controller != 0)
        .filter(|b| b.status & status::ATTACKING != 0)
    {
        max_t = max_t.max(i32::from(b.toughness));
        let mut x = i32::from(b.power);
        for t in &mut tops {
            if x > *t {
                core::mem::swap(&mut x, t);
            }
        }
    }
    let k = (rows.count_ones() as usize).min(TOP);
    let unblocked: i32 = tops.iter().take(k).sum();
    let lethal = unblocked >= v.seat_facts(0).life;
    let max_p = tops[0];
    let kills = |a: &gx_encode::view::Act| {
        object(v, a.subject)
            .is_some_and(|b| i32::from(b.toughness) > max_p && i32::from(b.power) >= max_t)
    };
    let mut pick = o.iter().position(|a| open(&a) && kills(&a));
    if pick.is_none() && lethal {
        // The weakest blocker, first listed.
        let mut best: Option<(i32, usize)> = None;
        for (i, a) in o.iter().enumerate().filter(|(_, a)| open(a)) {
            let w = power(object(v, a.subject));
            if best.is_none_or(|(x, _)| w < x) {
                best = Some((w, i));
            }
        }
        pick = best.map(|(_, i)| i);
    }
    match pick {
        Some(i) => {
            if let Some(r) = o.get(i).as_ref().and_then(row_of) {
                m.blocked |= 1 << r;
            }
            Some(i)
        }
        None => first(p, class::DONE),
    }
}
