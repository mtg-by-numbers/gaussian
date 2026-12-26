//! `gx-front::lower::results`: effect index of an earlier body instruction (CR 608.2c).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, shape};

/// Effect index of the instruction ending `upto` after `before` when it lowers to one effect.
pub(in crate::lower) fn index(before: &[Value], upto: &[Value]) -> Result<Option<i64>, Refusal> {
    let n = start(before)?;
    (start(upto)? == n + 1)
        .then(|| i64::try_from(n).map_err(|_| shape("this way source")))
        .transpose()
}

/// Number of effects `before` lowers to.
pub(in crate::lower) fn start(before: &[Value]) -> Result<usize, Refusal> {
    Ok(instructions(before)?.len())
}
