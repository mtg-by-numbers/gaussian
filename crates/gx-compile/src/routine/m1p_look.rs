//! `gx-compile::routine::m1p_look`: the M1P-2 lane's compile path. Seam stub
//! (M1P-0a): the lane fills it; until then every IR shape it owns refuses
//! by name.

use super::super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::library::Library;

/// The M1P-2 lane's compile path: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p look not built".into())
}

/// Compiles a `Library::LookArrange` (CR 701.20, 401.4): not built.
pub(crate) fn arrange(_x: &Library, _c: &mut Compiled, _t: &mut Text<'_>) -> Result<(), Refusal> {
    not_built()
}

/// Compiles a `Library::PutFoundOnTop(n)` (CR 701.23): not built.
pub(crate) fn found_on_top(_n: u8, _c: &mut Compiled, _t: &mut Text<'_>) -> Result<(), Refusal> {
    not_built()
}
