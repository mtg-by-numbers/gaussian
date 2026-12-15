//! `gx-core::control::cast::origin::top_permit::grant`: the keyword a
//! permission lets a spell cast from the top of the library carry onto the
//! permanent it becomes, until end of turn (CR 611.2c, 400.7, 702.10).
//!
//! The cast is listed in its own mode ([`super::TOP_GRANT`], operand mode
//! [`super::TOP`] with face nibble [`FACE`]) when a granting rule passes the
//! card, so the way the spell was cast, not the permission's later state,
//! decides: the stack object's `cast_as` is the mark. [`entering`] runs
//! as such a creature spell resolves into a permanent and emits one `CeAdd`
//! until end of turn (`dur::END_OF_TURN`, as `trigger::keyword::pt_mod` does)
//! of the built-in haste routine, scoped to the object the move makes
//! (CR 400.7), so the effect ends with the turn through the effect clock.
//!
//! Cost: one comparison per resolved permanent spell.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use super::TOP_GRANT;
use crate::control::{Ctx, GameStore, StepError};

/// The face nibble of a granting top cast's operand (the printed face is 0).
pub(in crate::control::cast) const FACE: u8 = 1;

/// Emits the haste effect of the creature spell in slot `si`, object `o`,
/// moving to `dest`, when it was cast in the granting mode; nothing for any
/// other spell.
pub(in crate::control) fn entering<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() || gx_state::mutant::on("top-haste-ignored") {
        return Ok(());
    }
    let r = cx.g.regions();
    let Some(s) = si.and_then(|i| r.slots.get(i).copied()) else {
        return Ok(());
    };
    let creature = prog.face(s.card, s.face).types & crate::control::combat::ty::CREATURE != 0;
    // The wrong engine (scoped point `TopGrantIgnoresMode`) grants it to every
    // spell cast from the top.
    let mode = s.cast_as == TOP_GRANT
        || (s.cast_as == super::TOP && gx_state::mutant::on("top-grant-ignores-mode"));
    if dest != zone::battlefield(r.n)
        || !mode
        || !creature
        || s.status & (status::TOKEN | status::COPY) != 0
    {
        return Ok(());
    }
    // Engine point (CR 400.7h): wrong, the grant is dropped when no granting
    // permission remains on the battlefield as the spell resolves.
    if gx_state::mutant::on("top-grant-needs-source-live")
        && !live_grant_source(cx, s.controller())?
    {
        return Ok(());
    }
    crate::mana::rider::grant_haste(cx, o, s.controller(), false)
}

#[cold]
#[inline(never)]
fn live_grant_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    use gx_prog::player_rule::{kind, permit};
    use gx_view::derive::{Buffer, ViewId};
    cx.pull(ViewId::Chars)?;
    let p = super::Permits::of(cx.env.derive.prog, cx.g, &cx.d.view(), Some(seat));
    Ok(p.of_kind(kind::PLAY_FROM_TOP)
        .any(|r| r.n & permit::GRANT_HASTE != 0))
}
