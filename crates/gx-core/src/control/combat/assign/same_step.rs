//! `gx-core::control::combat::assign::same_step`: the combat damage other
//! attackers assign to a blocker in the same step, which counts toward that
//! blocker's lethal damage (CR 510.1c, 702.19b).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Damage
//! assignment".

use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d10_combat::Combatant;

use super::super::{self as cb, damage, kw};
use super::as_unblocked;
use crate::control::{Ctx, GameStore, StepError};

/// CR 510.1c, 702.19b: the combat damage other attackers assign this step to
/// pair `p`'s blocker, which counts toward its lethal for attacker row `i`.
/// Rows sharing a blocker are asked in [`late`] order: those without trample
/// first, then the tramplers, each group in row order. A row asked earlier
/// is settled before row `i` is walked: its chosen amount, or all it had
/// left when the amount took no choice. A row asked later counts only when
/// its amount takes no choice: no trample and this blocker its only live
/// blocker, so all of its damage; a later choice counts 0 (only another
/// trampler's, for a trampler).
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
    let mut tramples = None;
    for q in 0..cb::n_pairs(cx.g) {
        let Some(j) = cb::pair(cx.g, q)
            .filter(|o| o.blocker == b && usize::from(o.attacker) != i)
            .map(|o| usize::from(o.attacker))
        else {
            continue;
        };
        let t = *tramples.get_or_insert_with(|| row_tramples(cx, i));
        sum = sum.saturating_add(other_amount(cx, at, step, ((i, t), j), q));
    }
    sum
}

/// Whether attacker row `i` is asked with the tramplers (see [`late`]).
fn row_tramples<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
) -> bool {
    cb::row(cx.g, i)
        .and_then(|c| damage::unit_of(cx, c.obj))
        .is_some_and(|u| asked_late(&u))
}

/// Whether unit `u` is asked with the tramplers: it has trample.
fn asked_late(u: &cb::Unit) -> bool {
    // Engine point (CR 702.19b): wrong, the row order alone, so a later
    // row's choice counts 0 toward a trampler's lethal.
    u.any(kw::TRAMPLE) && !gx_state::mutant::on("trample-lethal-later-choice-zero")
}

/// Calls `f` on each attacker row in the order the walk asks them (CR
/// 510.1): row order, but a blocked trampler sharing a blocker with another
/// attacker after every other row ([`late`]), so its lethal
/// counts their chosen amounts (702.19b). Stops at `f`'s first `Some`.
pub(super) fn in_ask_order<J, L, G, C, T, F>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut f: F,
) -> Result<Option<T>, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    F: FnMut(&mut Ctx<'_, '_, J, L, G, C>, usize, &Combatant) -> Result<Option<T>, StepError>,
{
    let shared = any_shared(cx);
    for pass in [false, true] {
        if pass && !shared {
            break;
        }
        for i in 0..cb::n_rows(cx.g) {
            let Some(c) = cb::row(cx.g, i) else {
                continue;
            };
            if !cb::is(cx.g, &c, combat_role::ATTACKER) {
                continue;
            }
            let asked_after = shared && late(cx, i, &c);
            if asked_after == pass
                && let Some(t) = f(cx, i, &c)?
            {
                return Ok(Some(t));
            }
        }
    }
    Ok(None)
}

/// Whether some blocker blocks two attackers: else the ask order is the row
/// order, with no row read (see [`late`]).
pub(super) fn any_shared<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let n = cb::n_pairs(cx.g);
    for p in 0..n {
        let Some(a) = cb::pair(cx.g, p) else {
            continue;
        };
        for q in p + 1..n {
            if cb::pair(cx.g, q).is_some_and(|o| o.blocker == a.blocker && o.attacker != a.attacker)
            {
                return true;
            }
        }
    }
    false
}

/// CR 510.1, 702.19b: whether attacker row `i` (`c`) is asked after the
/// rows that are not: a blocked trampler one of whose blockers blocks
/// another attacker too. The attacking player announces every attacker's
/// division at once, so the trampler's lethal for that blocker counts what
/// a later row without trample chooses for it; asking that row first lets
/// it. With no shared blocker the order is the row order.
#[inline(never)]
pub(super) fn late<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    i: usize,
    c: &Combatant,
) -> bool {
    if c.flags & combat_flag::BLOCKED == 0 {
        return false;
    }
    let n = cb::n_pairs(cx.g);
    let mut shares = false;
    for p in 0..n {
        let Some(b) = cb::pair(cx.g, p)
            .filter(|o| usize::from(o.attacker) == i)
            .map(|o| o.blocker)
        else {
            continue;
        };
        for q in 0..n {
            shares |=
                cb::pair(cx.g, q).is_some_and(|o| o.blocker == b && usize::from(o.attacker) != i);
        }
    }
    shares && damage::unit_of(cx, c.obj).is_some_and(|u| asked_late(&u))
}

/// What attacker row `j` assigns this step to its blocker in pair `q`, as
/// [`same_step`] counts it for row `i`.
#[inline(never)]
fn other_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    step: u8,
    ((i, it), j): ((usize, bool), usize),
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
    // CR 510.1c, 609.4: a creature that assigns as though unblocked, or may yet, gives it nothing.
    // Engine point: wrong, it counts there all the same.
    if !gx_state::mutant::on("as-unblocked-blocker-share")
        && c.flags & combat_flag::BLOCKED != 0
        && !matches!(as_unblocked::settled(cx, at, (j, &c), &u), Ok(false))
    {
        return 0;
    }
    if (asked_late(&u), j) > (it, i) {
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
