//! `gx-compile::routine::m1z_10`: `Recipient::AttackedBy` (CR 120.3, 506.3).
//! Seam stub (M1Z-3): M1Z-10 fills it.

use super::{Compiled, Refusal, Text};
use gx_ir::filter::ObjRef;

/// A recipient `AttackedBy(o)` outside damage (an effect's subjects): not
/// built.
pub(crate) fn attacked_by() -> Result<(), Refusal> {
    Err("engine:attacked by recipient not built".into())
}

/// Damage to what `o` is attacking (`op` makes the line for one recipient
/// operand): not built.
pub(super) fn damage_to(
    _o: ObjRef,
    _alone: bool,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
    _op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    Err("engine:attacked by recipient not built".into())
}
