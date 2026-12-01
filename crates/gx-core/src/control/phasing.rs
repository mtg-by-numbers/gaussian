//! Phasing and the day/night change at the untap step (cr2-seams stub;
//! owner: the status lane; CR 502.1 phasing, 502.2 day and night, 732.2).
//! [`untap`] runs first in the untap step's turn-based actions, before the
//! permanents untap (CR 502.3). Nothing phases yet: the `PhaseOut` and
//! `PhaseIn` kinds are not folded.

use super::{Ctx, GameStore, StepError};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// CR 502.1 phasing: **not built** (no `PhaseOut` or `PhaseIn` fold yet);
/// nothing phases.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    Ok(())
}
