//! `gx-compile::routine::mana`: mana with a restriction on how it is spent (CR 106.6) as routine ops.
//!
//! A restricted unit is an `ADD_MANA` whose constant word carries the
//! unit's restriction class (`gx_ir::mana::ManaMore::class`, the key's low
//! byte, `gx_state::event::mana::key`). The routine's constants are the
//! `adds` pairs (type and amount, always class 0, as `gx-bench` `real.rs`
//! words them) and then the raw `words`, whose first index is the final
//! count of `adds`, known only when `routine::compile` assembles the text
//! (its `#@F` placeholder resolves to an immediate, not to a constant
//! operand). So a restricted word has no operand to name it, and the
//! production is refused `engine:mana restricted word` until
//! `routine.rs`'s placeholder pass also resolves a constant operand
//! (`k@F<off>` to `k<base + off>`); the handoff of w11-mana names the line.
//! The lowering, the program's `has_restricted_mana` (`gx-bench`
//! `real/mana.rs`) and the engine's `admit` (`gx-core` `control/admit.rs`)
//! are done and tested; this is the one missing link.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::mana::ManaMore;

/// Compiles a restricted production `x` into `t`; refused until the
/// constant operand exists (above).
pub(super) fn line(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let _ = (x, c, t);
    Err("engine:mana restricted word".into())
}
