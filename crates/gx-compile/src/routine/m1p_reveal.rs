//! `gx-compile::routine::m1p_reveal`: the M1P-3 lane's compile path. Seam stub
//! (M1P-0a): the lane fills it; until then every IR shape it owns refuses
//! by name.

use super::super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::library::Library;

/// The M1P-3 lane's compile path: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p reveal not built".into())
}

/// Compiles a `Library::RevealUntilRest` (CR 701.20a, 701.57a): not built.
pub(crate) fn until_rest(
    _x: &Library,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    not_built()
}
