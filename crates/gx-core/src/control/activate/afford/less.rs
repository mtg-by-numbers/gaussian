//! `gx-core::control::activate::afford::less`: the potential less the sources
//! an activation cannot tap for mana, by a second walk over the seat's sources
//! (CR 601.2h, 602.2b, 602.5a).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::activate::{Ctx, GameStore, StepError, bar::Lost, try_potential_into_without};
use crate::mana::Supply;

/// `seat`'s potential with the `reserved` slots and the sacrifice abilities of
/// `lost` left out, written into `s`: every mana source of the seat is visited.
#[inline(never)]
pub(super) fn walk_less<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    reserved: [Option<u16>; 2],
    lost: Option<&Lost>,
    s: &mut Supply,
) -> Result<(), StepError> {
    try_potential_into_without(cx, seat, (reserved, lost), s)
}
