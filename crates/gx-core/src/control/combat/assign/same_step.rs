//! `gx-core::control::combat::assign::same_step`: the combat damage other
//! attackers assign to a blocker in the same step, which counts toward that
//! blocker's lethal damage (CR 510.1c, 702.19b).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Damage
//! assignment".

use gx_state::event::emit::combat_role;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{self as cb, damage, kw};
use crate::control::{Ctx, GameStore};

/// CR 510.1c, 702.19b: the combat damage other attackers assign this step to
/// pair `p`'s blocker, which counts toward its lethal for attacker row `i`.
/// An earlier row's amount is settled before row `i` is walked: its chosen
/// amount, or all it had left when the amount took no choice. A later row
/// counts only when its amount takes no choice: no trample and this blocker
/// its only live blocker, so all of its damage; a later choice counts 0.
#[inline(never)]
pub(super) fn same_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    step: u8,
    i: usize,
    p: usize,
) -> u32 {
    if gx_state::mutant::on("trample-lethal-marked-only") {
        return 0;
    }
    let Some(b) = cb::pair(cx.g, p).map(|pr| pr.blocker) else {
        return 0;
    };
    let mut sum = 0u32;
    for q in 0..cb::n_pairs(cx.g) {
        let Some(j) = cb::pair(cx.g, q)
            .filter(|o| o.blocker == b && usize::from(o.attacker) != i)
            .map(|o| usize::from(o.attacker))
        else {
            continue;
        };
        sum = sum.saturating_add(other_amount(cx, at, step, (i, j), q));
    }
    sum
}

/// What attacker row `j` assigns this step to its blocker in pair `q`, as
/// [`same_step`] counts it for row `i`.
#[inline(never)]
fn other_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    step: u8,
    (i, j): (usize, usize),
    q: usize,
) -> u32 {
    let Some(c) = cb::row(cx.g, j).filter(|c| cb::is(cx.g, c, combat_role::ATTACKER)) else {
        return 0;
    };
    let Some(u) = damage::unit_of(cx, c.obj) else {
        return 0;
    };
    let mut left = damage::dealt(cx, &u);
    if left == 0 || !damage::deals(&c, &u, step) || damage::pair_blocker(cx, q, j).is_none() {
        return 0;
    }
    if j > i {
        let alone = !u.any(kw::TRAMPLE) && damage::live_blockers(cx, j) == 1;
        return if alone { left } else { 0 };
    }
    for r in 0..cb::n_pairs(cx.g) {
        if damage::pair_blocker(cx, r, j).is_none() {
            continue;
        }
        let n = super::chosen(cx, at, r).map_or(left, |v| v.min(left));
        if r == q {
            return n;
        }
        left -= n;
    }
    0
}
