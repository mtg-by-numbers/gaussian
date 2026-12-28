//! `gx-core::control::cast::origin::top_permit::grant`: the keyword a
//! permission lets a spell cast from the top of the library carry onto the
//! permanent it becomes, until end of turn (CR 611.2c, 400.7, 702.10).
//!
//! The cast is listed with a face nibble of its own ([`FACE`], and that of the
//! card's other face in [`super::faces`]) when a granting rule passes the card.
//! So the way the spell was cast, not the permission's later state, decides. The
//! cast frame keeps it ([`price::GAINS_HASTE`]) until the card is on the stack;
//! then the spell gets the mark that mana which gives haste writes
//! (`mana::rider::gains_haste`), whatever way it is cast, and that mark's one
//! reader gives the permanent its haste. A copy of the spell has no mark
//! (CR 707.10: it wasn't cast), and a cast taken back takes the mark with it.
//!
//! Cost: one read of the frame for each cast.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::cast::price;
use crate::control::{Ctx, GameStore, StepError};

/// The face nibble of a granting top cast's operand (the printed face is 0).
pub(in crate::control::cast) const FACE: u8 = 1;
/// What `begin` leaves in the place of the allowance a cast spends when the
/// permission grants: it spends none.
pub(super) const GIVES: u8 = 0x20;

/// Takes [`GIVES`] out of `burn` and puts it beside the `price` the frame keeps.
pub(in crate::control::cast) fn begin(burn: u8, price: u16) -> (u8, u16) {
    if burn == GIVES {
        (0, price | price::GAINS_HASTE)
    } else {
        (burn, price)
    }
}

/// Whether a permission that grants a keyword is still there for `seat`: read by a wrong engine alone.
#[cold]
#[inline(never)]
pub(crate) fn live_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    use core::ops::ControlFlow;
    use gx_prog::player_rule::{kind, permit};
    use gx_view::derive::{Buffer, ViewId};
    cx.pull(ViewId::Chars)?;
    let hit = super::each_walk(
        cx.env.derive.prog,
        cx.g,
        &cx.d.view(),
        seat,
        |r| r.kind == kind::PLAY_FROM_TOP && r.n & permit::GRANT_HASTE != 0,
        |_, _| ControlFlow::Break(()),
    )
    .is_break();
    Ok(hit)
}
