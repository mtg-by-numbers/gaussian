//! `gx-core::control::activate::costs::outer`: the source an enclosing activation
//! keeps for its own cost (CR 118.3, 601.2g, 602.2b).
//!
//! A mana ability activated while another ability's cost is paid has cost legs of its
//! own, and a leg that gives up an object it chooses must not take the source the
//! enclosing ability still has to tap or sacrifice: once spent, that cost cannot be
//! paid (CR 118.3) and the activation could only be rolled back.

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::{Ctx, FrameKind, FrameRef, GameStore};
use super::super::Bar;
use super::{OBJ, removes_self};

/// The slot of the `Activate` frame under `f` when `ab`, the ability of `f`, is a mana
/// ability paying for it and that frame's ability needs its source later: `{T}`, or
/// a sacrifice or move of it as "this". `None` for anything else.
pub(super) fn reserved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Option<u16> {
    // Engine point (CR 118.3, 601.2g): the enclosing ability's source may be given up.
    if !ab.mana || gx_state::mutant::on("outer-source-offered") {
        return None;
    }
    let outer = cx
        .frame(f.below)
        .filter(|p| p.kind == FrameKind::Activate)?;
    let theirs = super::super::frame_ability(cx, outer)?;
    let src = ObjRef::from_u32(cx.read(outer.at as usize + OBJ, 4) as u32);
    (theirs.tap || removes_self(&theirs)).then_some(src.slot)
}

/// Whether mana ability `ab` of the permanent in `slot` can be paid without the
/// source `bar`'s activation keeps for its own cost ([`reserved`]): a payment window
/// lists no ability whose cost has only that one object to give up (CR 118.3).
pub(in super::super) fn spares_outer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    bar: &Bar,
) -> bool {
    match bar.outer_reserved() {
        // Engine point (CR 118.3): the kept source counts as a candidate.
        Some(kept) if !ab.costs.is_empty() && !gx_state::mutant::on("outer-source-counted") => {
            super::payable_without(cx, seat, slot, ab, (Some(kept), None), 0)
        }
        _ => true,
    }
}
