//! Earlier targets of the same spell or ability, read by a later target's
//! filter. A stub until the joint-targets lane lands: those kinds still
//! refuse at compile.

use gx_prog::filter::{Filter, FilterCx};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore, StepError};

/// Fills the chosen earlier targets `f` reads into `fx`. Unreachable today.
pub(super) fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    _cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: &Filter,
    _fx: &mut FilterCx,
    _q: u32,
) -> Result<(), StepError> {
    debug_assert!(false, "target-reading filters still refuse at compile");
    Ok(())
}
