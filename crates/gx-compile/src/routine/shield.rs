//! `gx-compile::routine::shield`: a damage-prevention shield for the turn
//! (CR 615.1, 615.3).
//!
//! Stub for brief M1T-8, which fills this file in. Until then
//! `Effect::CreateShield` refuses `engine:create shield not built`, so the
//! variant is reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::shield::CreatedShield;

/// Compiles the shield `x` into `t`.
pub(super) fn line(
    _x: &CreatedShield,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:create shield not built".into())
}
