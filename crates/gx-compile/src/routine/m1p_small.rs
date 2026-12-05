//! `gx-compile::routine::m1p_small`: the M1P-18a lane's compile path. Seam stub
//! (M1P-0a): the lane fills it; until then every IR shape it owns refuses
//! by name.

use crate::filter::Refusal;

/// The M1P-18a lane's compile path: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p small not built".into())
}
