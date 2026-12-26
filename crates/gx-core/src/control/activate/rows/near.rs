//! `gx-core::control::activate::rows::near`: whether the rows of a seat stay what they are when the card
//! of a spell goes on the stack.
//!
//! What pays for a spell is read once its card is there (CR 601.2a, 601.2g). To put it there and take
//! it back costs more than to read the rows, for every view of the board is then built again, twice. So
//! the rows are read where the card is ([`told`]) unless its way to the stack could change them: when
//! something on the board reads a hand or the stack, when the card gives something where it lies, or
//! when a row hangs on what is in a hand ([`Built::near`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::ce;
use gx_view::derive::Buffer;

use super::super::super::cast::on_stack;
use super::super::{Ctx, GameStore, StepError};
use super::{Built, Rest, build_under, closed};

/// Builds the rows of `seat` into `b` as [`super::build`] does, for a play that puts the card in slot `card`
/// on the stack, or nothing, and with the ability `rest` under way. False where that could change them:
/// they are to be built once the card is there.
pub fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, all): (u8, bool),
    (card, rest): (Option<u16>, Option<Rest>),
    b: &mut Built,
) -> Result<bool, StepError> {
    if let Some(slot) = card
        && reaches(cx, seat, slot)?
        && !trial::forgets(Forgets::Moved)
    {
        return Ok(false);
    }
    build_under(cx, seat, (all, rest), b)?;
    Ok(card.is_none() || !b.near || trial::forgets(Forgets::Moved))
}

/// Whether the card in `slot` could change something for `seat` as it goes on the stack, whatever its
/// mana abilities are.
fn reaches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if on_stack::board_reads(cx)? {
        return Ok(true);
    }
    let (r, v) = (cx.g.regions(), cx.d.view());
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Ok(true);
    };
    let there = s.zone == zone::command(r.n);
    // Many things count the cards of a graveyard, and few cards are cast from there.
    if !there && s.zone != zone::hand(usize::from(seat)) {
        return Ok(true);
    }
    let gives = there && closed::gives(cx.env.derive.prog, (s.card, s.face));
    Ok(gives || ce::entries(&v).any(|e| e.src == u32::from(slot)))
}
