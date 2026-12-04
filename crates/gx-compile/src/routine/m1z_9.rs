//! `gx-compile::routine::m1z_9`: `Effect::TapAnyNumber` (CR 118.12, 701.26a).
//! Seam stub (M1Z-3): M1Z-9 fills it.

use super::{Compiled, Refusal, Text};
use gx_ir::filter::ObjSet;

/// The routine of `Effect::TapAnyNumber { set, bind }`: not built.
pub(super) fn line(
    _set: &ObjSet,
    _bind: u8,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:tap any number not built".into())
}
