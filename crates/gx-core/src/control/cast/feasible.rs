//! `gx-core::control::cast::feasible`: castability of a target whose filter
//! reads more than the object (CR 601.2c, 115.1).
//!
//! Design: [design-filters-holistic-1204](../../../../../.spike/design-filters-holistic-1204.md)
//! (section 2, "Castability").
//!
//! A filter that reads X ([`x`]) or the spell's earlier targets ([`joint`])
//! cannot be judged by one scan over its own candidates: whether a candidate
//! is legal depends on what else the cast chooses. Both answer as the plain
//! candidate scan does until their lanes fill them in.

use gx_prog::filter::needs;
use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, StepError};

mod joint;
mod x;

/// Whether target spec `t` of `spell` (the card in `slot`, cast by `seat`)
/// has a legal candidate, for a spec whose filter needs X or earlier targets.
pub(super) fn spec<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    t: &Target,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    if t.filter.needs & needs::TARGETS != 0 {
        joint::spec(cx, spell, t, slot, seat)
    } else {
        x::spec(cx, spell, t, slot, seat)
    }
}
