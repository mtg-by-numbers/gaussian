//! `gx-compile::routine::sacrifice_any`: sacrificing any number of permanents
//! chosen on resolution (CR 701.21a, 608.2d).
//!
//! Stub for brief M1T-15, which fills this file in. Until then
//! `Effect::SacrificeAny` refuses `engine:sacrifice any not built`, so the
//! variant is reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::{ObjSet, PlayerSet};

/// Compiles the sacrifice of any number of `set` by `players` into `t`.
pub(super) fn line(
    _players: PlayerSet,
    _set: &ObjSet,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:sacrifice any not built".into())
}
