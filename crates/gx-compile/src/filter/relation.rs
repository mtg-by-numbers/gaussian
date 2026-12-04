//! `gx-compile::filter::relation`: "the same object as an earlier target"
//! (CR 115.3), the [`atom::TARGET_REF`](gx_prog::filter::atom::TARGET_REF)
//! atom. Not built: refuses `engine:filter same object`.

use super::{Lit, Refusal, Site};

pub(super) fn compile(_i: u8, _neg: bool, _site: Site) -> Result<Lit, Refusal> {
    Err("engine:filter same object".into())
}
