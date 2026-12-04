//! `gx-compile::routine::m1z_8`: `Effect::ReselectAttack` (CR 508.7). Seam
//! stub (M1Z-3): M1Z-8 fills it.

use super::{Compiled, Refusal, Text};
use gx_ir::filter::ObjRef;

/// The routine of `Effect::ReselectAttack(o)`: not built.
pub(super) fn line(_o: ObjRef, _c: &mut Compiled, _t: &mut Text<'_>) -> Result<(), Refusal> {
    Err("engine:reselect attack not built".into())
}
