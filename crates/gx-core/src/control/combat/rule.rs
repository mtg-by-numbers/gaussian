//! `gx-core::control::combat::rule` the rules of the game that limit combat (CR 508.1, 509.1, 613.11).
//!
//! The rules effects are bits of the object's `chars` entry, set by the
//! layer walk's last sweep (`gx_view::chars::ch_flag`): "can't attack"
//! (CR 508.1c), "can't block" and "can't be blocked" (CR 509.1b). Each test
//! reads `Program::has_rules` first, a fact of the program, so a game with
//! no rule pays one flag per candidate. Attack requirements (CR 508.1d)
//! are `require`'s; block requirements (509.1c) are not built.
//!
//! Cost: one flag, then one `chars` entry read per candidate when a rule exists.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::Unit;
use crate::control::{Ctx, GameStore};

/// Whether `u`'s `chars` entry has rule bit `bit` (never, when the program has no rule).
#[inline]
fn has<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & bit != 0)
}

/// Whether creature `u`, which `seat` controls, may attack (CR 508.1c).
#[inline]
pub(super) fn may_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    let _ = seat;
    !has(cx, u, ch_flag::CANT_ATTACK)
}

/// Whether creature `u`, which `seat` controls, may block (CR 509.1).
#[inline]
pub(super) fn may_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    let _ = seat;
    !has(cx, u, ch_flag::CANT_BLOCK)
}

/// Whether attacker `a` may be blocked by `b` (CR 509.1b, 701.54c).
#[inline]
pub(super) fn blockable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return true;
    }
    if has(cx, a, ch_flag::CANT_BE_BLOCKED) {
        return false;
    }
    // CR 701.54c (level 1): a Ring-bearer can't be blocked by creatures with greater power.
    !(b.power > a.power
        && super::require::is_ring_bearer_obj(cx.g, cx.env.derive.prog, a.obj.to_u32(), None))
}
