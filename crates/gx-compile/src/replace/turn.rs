//! `gx-compile::replace::turn`: "during your turn, prevent all damage that
//! would be dealt to you (to this creature)" (CR 102.1, 500.1, 615.1).
//!
//! The row is the inner prevention's, its affected code made the turn-gated one
//! (`gx_view::repl_index::program`): the engine reads the active player in the
//! program filter's cold arm (`gx-core::replace::program_filter`), so a fixed
//! code pays nothing for it. Any other recipient refuses by name.

use super::{ProgFilters, ReplDef, filter, row};
use crate::filter::Refusal;
use gx_ir::ability::Repl;

/// The source's controller, as a player only, while it is their turn (the
/// view's `program::PLAYER_YOU_ACTIVE`).
pub const PLAYER_YOU_ACTIVE: u16 = 0xC003;
/// The source itself, while its controller's turn it is (the view's
/// `program::SELF_ACTIVE`).
pub const SELF_ACTIVE: u16 = 0xC004;

/// Compiles `inner` into `out` with its recipient code gated on the controller's turn.
pub(super) fn on_your_turn(
    inner: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let n = out.len();
    row(inner, out, pf)?;
    for d in out.get_mut(n..).unwrap_or_default() {
        d.affected = match d.affected {
            filter::YOU => PLAYER_YOU_ACTIVE,
            filter::SELF => SELF_ACTIVE,
            _ => return Err("engine:turn-gated recipients".into()),
        };
    }
    Ok(())
}
