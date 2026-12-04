//! Castability of a target spec that reads X announced after targets (CR 107.3a, 601.2b). A stub: the plain
//! candidate scan, the same answer as before.

use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{Ctx, GameStore, StepError};
use super::super::candidates::first_candidate;

/// Whether `t` has a legal candidate.
pub(super) fn spec<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _spell: &Spell<'_>,
    t: &Target,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    Ok(first_candidate(cx, t, slot, (seat, 0))?.is_some())
}
