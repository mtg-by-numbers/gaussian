//! `gx-compile::routine::dest`: the op text of a `Move` to a destination (CR
//! 400.3, 401.7).
//!
//! A `MOVE` operand names a zone kind in its low byte and a position in its
//! high byte (02's `zone` operand: 0 top, 1 bottom, 2 shuffled in; exec
//! resolves the kind to the owner's zone, CR 400.3). "`n`th from the top" is
//! position `0x80 | (n - 1)`, the number of cards above it, for `n` from 2 to
//! 128; the state's move puts a card past the bottom on the bottom (CR
//! 401.7). Any other `n` refuses `engine:library position <n>`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Compiled;
use crate::filter::Refusal;
use gx_ir::effect::Destination;

/// The first "`n`th from the top" position code (gx-core
/// `exec::codes::position::FROM_TOP`); the low seven bits hold `n - 1`.
const FROM_TOP: u16 = 0x80;

/// The routine text of a move to `d`, `{o}` standing for the moved object.
pub(super) fn move_op(d: Destination, c: &mut Compiled) -> Result<String, Refusal> {
    Ok(match d {
        Destination::Exile => "EXILE {o}".into(),
        Destination::Hand => "MOVE {o}, #1, #0".into(),
        Destination::Graveyard => "MOVE {o}, #3, #0".into(),
        Destination::LibraryTop => {
            c.library = true;
            "MOVE {o}, #0, #0".into()
        }
        Destination::LibraryBottom => {
            c.library = true;
            "MOVE {o}, #256, #0".into()
        }
        Destination::LibraryFromTop(n) => {
            c.library = true;
            format!("MOVE {{o}}, #{}, #0", from_top(n)?)
        }
    })
}

/// The `zone` operand of "`n`th from the top of its owner's library": the
/// library's zone code 0, and `n - 1` cards above it (CR 401.7).
fn from_top(n: u8) -> Result<u16, Refusal> {
    if !(2..=128).contains(&n) {
        return Err(format!("engine:library position {n}"));
    }
    if crate::toggle::on("library-from-top-is-top") {
        return Ok(0);
    }
    Ok((FROM_TOP | u16::from(n - 1)) << 8)
}

/// Whether a `Move` destination returns its object to the battlefield: none
/// does today. A read after such a return must follow the object, which the
/// copy cannot do (CR 608.2h), so `line` refuses it. The match is exhaustive,
/// no wildcard: a new `Destination` cannot compile without choosing.
pub(super) const fn returns_to_battlefield(d: Destination) -> bool {
    match d {
        Destination::Exile
        | Destination::Hand
        | Destination::Graveyard
        | Destination::LibraryTop
        | Destination::LibraryBottom
        | Destination::LibraryFromTop(_) => false,
    }
}
