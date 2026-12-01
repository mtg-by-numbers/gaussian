//! Ending the turn or the combat phase mid-step (cr2-seams2 stub; owner:
//! the turns lane; CR 725.1, 725.2). [`ending`] is asked by the `Priority`
//! frame before its pass count: while the turn or combat is being ended no
//! seat receives priority, and the frame pops so the turn plan goes on to
//! the cleanup step or the postcombat main phase. Not built: nothing ends
//! the turn yet (`END_TURN` and `END_COMBAT` in combat answer
//! `Unsupported`), so no turn is ever ending.

use super::{Ctx, GameStore};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Whether the turn or the combat phase is being ended (CR 725.1, 725.2):
/// **not built**, never.
#[inline(always)]
pub(super) fn ending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    false
}
