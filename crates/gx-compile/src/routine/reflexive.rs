//! `gx-compile::routine::reflexive`: the controller's reflexive trigger after
//! an instruction (CR 603.12).
//!
//! Stub for brief M1T-12, which fills this file in. Until then
//! `Effect::Reflexive` refuses `engine:reflexive not built`, so the variant is
//! reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Body;

/// Compiles the reflexive trigger of `after` with `body` into `t`.
pub(super) fn line(
    _after: u8,
    _body: &Body,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:reflexive not built".into())
}
