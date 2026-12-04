//! `gx-compile::routine::cast_permit`: a cast permission for the turn
//! (CR 601.3, 601.2f).
//!
//! Stub for brief M1T-7, which fills this file in. Until then
//! `Effect::MayCastThisTurn` refuses `engine:may cast this turn not built`, so
//! the variant is reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::ObjRef;

/// Compiles the permission `o` grants into `t`.
pub(super) fn line(_o: ObjRef, _c: &mut Compiled, _t: &mut Text<'_>) -> Result<(), Refusal> {
    Err("engine:may cast this turn not built".into())
}
