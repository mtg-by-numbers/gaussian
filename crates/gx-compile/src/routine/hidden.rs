//! `gx-compile::routine::hidden`: playing a card linked under a link, and the
//! hideaway look (CR 305.2, 305.3, 118.9, 702.75a).
//!
//! Stubs for brief M1T-10, which fills this file in. Until then
//! `Effect::PlayHidden` refuses `engine:play hidden not built` and
//! `Library::Hideaway` refuses `engine:hideaway not built`, so both are
//! reachable and refused by name rather than silently ignored.

use super::{Compiled, Text};
use crate::filter::Refusal;

/// Compiles playing the card linked under `link` into `t`.
pub(super) fn line(_link: u8, _c: &mut Compiled, _t: &mut Text<'_>) -> Result<(), Refusal> {
    Err("engine:play hidden not built".into())
}

/// Compiles looking at the top `n` and exiling one under `link` into `t`.
pub(super) fn hideaway(
    _n: u8,
    _link: u8,
    _c: &mut Compiled,
    _t: &mut Text<'_>,
) -> Result<(), Refusal> {
    Err("engine:hideaway not built".into())
}
