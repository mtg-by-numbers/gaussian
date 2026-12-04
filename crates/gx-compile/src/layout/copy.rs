//! `gx-compile::layout::copy`: layer 1a copiable-value changes (CR 707.2,
//! 613.1a, 613.2a). Seam stub (CORE-1): CORE-4 fills it.

use crate::filter::Refusal;
use crate::statics::Op;
use gx_ir::filter::ObjRef;

/// The part of `Change::CopyOf(of)`: not built.
pub(crate) fn copy_of(_of: ObjRef) -> Result<Op, Refusal> {
    Err("engine:copy of not built".into())
}
