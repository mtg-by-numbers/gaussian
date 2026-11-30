//! `gx-compile::rule`: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1), as layer parts.
//!
//! A stub: [`part`] refuses `engine:rule` until the rule family fills this file (the lowering lowers none yet, so no card reaches it).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::statics::{PartRow, Scope};
use gx_ir::rule::Rule;

/// Compiles a rule change `x` of a static whose scope is `sc` into one part
/// row; refused for now.
pub fn part(x: &Rule, sc: &Scope) -> Result<PartRow, Refusal> {
    let _ = (x, sc);
    Err("engine:rule".into())
}
