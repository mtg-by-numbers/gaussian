//! `gx-compile::routine::cast_permit`: a cast permission for the turn
//! (CR 601.3, 601.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `MayCastThisTurn(o)` | `MAY_CAST o` | 601.3 |
//!
//! The permission's one instruction records that its controller may cast the
//! card `o` names from its graveyard until the turn ends: `MAY_CAST` marks
//! the card for the ability's controller (`gx-core`'s
//! `marks::link::CAST_THIS_TURN`), and the cast listing offers it from then
//! on at its own mana cost and with its normal timing
//! (`gx-core`'s `control::cast::origin`). Nothing else is priced here: the
//! permission names no cost to replace (CR 118.9 does not apply), so stage 5
//! locks the card's printed cost.
//!
//! The operand is an object the `Resolve` frame has already rechecked
//! (CR 608.2b): a card that left the graveyard before this resolved is a new
//! object, and the op does nothing for it (CR 400.7).

use super::guards::resolve_obj;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::ObjRef;

/// Compiles the permission `o` grants into `t`.
pub(super) fn line(o: ObjRef, _c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let card = resolve_obj(o, t)?;
    t.lines.push(format!("MAY_CAST {card}"));
    Ok(())
}
