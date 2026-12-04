//! `gx-compile::routine::m1z_13`: `Cond::EventSubjectIs` (CR 603.2, 608.2h).
//! Seam stub (M1Z-3): M1Z-13 fills it.

use super::{Compiled, Refusal, Text};
use gx_ir::filter::Filter;

/// The test of `Cond::EventSubjectIs(f)`, a register holding 0 or 1: not
/// built.
pub(super) fn event_subject_is(
    _f: &Filter,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<String, Refusal> {
    Err("engine:event subject condition not built".into())
}
