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
