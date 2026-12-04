//! `gx-compile::routine::put_from_hand`: putting cards from a hand onto the
//! battlefield (CR 608.2d).
//!
//! Stub for brief M1T-15, which fills this file in. Until then
//! `Effect::PutFromHand` refuses `engine:put from hand not built`, so the
//! variant is reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::Filter;

/// Compiles putting up to `upto` cards passing `filter` from hand into `t`.
pub(super) fn line(
    _filter: &Filter,
    _upto: u8,
    _tapped: bool,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:put from hand not built".into())
}
