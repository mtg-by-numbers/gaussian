//! `gx-compile::routine::m1p_dmgrepl`: the M1P-8a lane's compile path. Seam stub
//! (M1P-0a): the lane fills it; until then every IR shape it owns refuses
//! by name.

use crate::filter::Refusal;

/// The M1P-8a lane's compile path: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p dmgrepl not built".into())
}
