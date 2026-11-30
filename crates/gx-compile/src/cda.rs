//! `gx-compile::cda`: characteristic-defining abilities (CR 604.3, 613.3) as layer parts.
//!
//! A stub: [`part`] refuses `engine:cda` until the cda family fills this file (the lowering lowers none yet, so no card reaches it).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::statics::{PartRow, Scope};
use gx_ir::cda::Cda;

/// Compiles a characteristic-defining change `x` of a static whose scope is
/// `sc` into one part row; refused for now.
pub fn part(x: &Cda, sc: &Scope) -> Result<PartRow, Refusal> {
    let _ = (x, sc);
    Err("engine:cda".into())
}
