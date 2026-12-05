//! `gx-compile::routine::m1p_zonerepl`: the M1P-8b lane's compile path. Seam stub
//! (M1P-0a, M1P-0d): the lane fills [`row`]; until then every IR shape it
//! owns refuses by name. `replace::row` calls it with the replacement and the
//! face's definitions so far, so the lane builds without a shared edit.

use crate::filter::Refusal;
use crate::replace::ReplDef;
use gx_ir::ability::Repl;

/// The M1P-8b lane's compile path for `r`, pushing its definitions onto
/// `out`: not built.
pub(crate) fn row(r: &Repl, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
    let _ = (r, out);
    Err("engine:m1p zonerepl not built".into())
}
