//! `gx-core::control::activate::potential::coupled::classes`: which restricted
//! units may pay the cost of a coupled mana ability of a slot (CR 106.6,
//! 605.1a, 601.2g).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A mana ability is an activated ability (CR 605.1a), so a unit restricted to
//! abilities of sources of some card type or subtype may pay the cost of a
//! source's mana ability when that source has the type (CR 106.6). The
//! listing's search reads both kinds of class from an entry's `pays` and
//! `uses` (`mana::coupled`); the payment window reads the same through
//! [`own_cost_admit`] (#6402).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, StepError};

/// The classes the abilities of `slot` admit, whose units may pay the cost of
/// its coupled mana ability beside the any-ability ones (CR 106.6): the
/// subtype classes (64 to 127) and the card-type classes (1 to 63), such as
/// "abilities of artifact sources"; 0 with no restricted mana in the program.
pub(super) fn cost_classes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    if !cx.env.restricted_mana {
        return Ok(0);
    }
    super::super::super::super::admit::source_mask(cx, slot)
}

/// The `admit` mask of the cost of a mana ability of `slot` (CR 106.6, 605.1a):
/// the classes any source's cost admits, and the card-type and subtype classes
/// `slot` admits as an ability ([`cost_classes`]), the classes the listing's
/// search lets pay that cost too.
pub(crate) fn own_cost_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    // The wrong engine keeps the subtype classes alone, so a unit for abilities
    // of artifact sources pays no artifact's mana ability while paying.
    let keep = if gx_state::mutant::on("own-cost-card-type-classes-dropped") {
        !u128::from(u64::MAX)
    } else {
        u128::MAX
    };
    Ok(crate::mana::coupled::COST_ADMIT | cost_classes(cx, slot)? & keep)
}
