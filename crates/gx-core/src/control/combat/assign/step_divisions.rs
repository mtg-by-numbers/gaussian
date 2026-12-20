//! `gx-core::control::combat::assign::step_divisions`: the open divisions of
//! one combat damage step, for a host that poses them itself (CR 510.1).
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::damage;
use super::{Division, Walk, attacker, blocker, division_of, in_ask_order, pending};
use crate::control::choose::{self, kind};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore};

const DEST: usize = super::DEST;

/// Every attacker of the damage step whose `Choose` is frame `f` that still
/// has an open amount, as the [`Division`] of its first open amount, in the
/// order the walk asks them in (`in_ask_order`): `visit` sees each once. A host
/// that poses the step's divisions in another order (the cross-engine
/// contract's ascending canonical attacker ref) plans them all at the first
/// ask. An attacker over [`DIVISION_MAX`] live blockers is skipped.
/// Read-only: the bounds are the walk's own; one attacker's amounts bound
/// another's only through a shared blocker's lethal (`same_step`).
#[inline(never)]
pub fn open_divisions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    visit: impl FnMut(Division),
) {
    open_divisions_of(cx, f, true, visit);
}

/// Like [`open_divisions`] but of every seat's open amounts, not only the
/// asked seat's: a host that poses one damage step's divisions by announcing
/// player (CR 510.1) plans both players' at the first ask. Each
/// [`Division::assigner`] names its seat.
#[inline(never)]
pub fn open_step_divisions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    visit: impl FnMut(Division),
) {
    open_divisions_of(cx, f, false, visit);
}

fn open_divisions_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    asked_seat_only: bool,
    mut visit: impl FnMut(Division),
) {
    if f.kind != FrameKind::Choose || choose::ckind(cx, f) & 0x0f != kind::DAMAGE {
        return;
    }
    let dest = cx.read(usize::from(f.at) + DEST, 2) as u16;
    if !matches!(cx.frame(dest), Some(d) if d.kind == FrameKind::CombatDamage) {
        return;
    }
    let Ok(Some(cur)) = pending(cx, dest) else {
        return;
    };
    let step = damage::step_of(cx, dest);
    let _ = in_ask_order(cx, |cx, i, c| {
        if let Ok(Walk::Ask(a)) = attacker(cx, dest, (i, c), 0, step, false)
            && (!asked_seat_only || a.seat == cur.seat)
            && let Some(dv) = division_of(cx, dest, &a)
        {
            visit(dv);
        }
        Ok(None::<()>)
    });
    blocker::open_divisions(
        cx,
        dest,
        step,
        asked_seat_only.then_some(cur.seat),
        &mut visit,
    );
}
