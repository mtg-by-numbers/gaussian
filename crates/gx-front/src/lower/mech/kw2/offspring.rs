//! Offspring (CR 702.175a): "You may pay an additional [cost] as you cast this
//! spell" and "When this permanent enters, if its offspring cost was paid,
//! create a 1/1 token that's a copy of it." The optional cost is the kicker
//! record and the trigger is built in [`super::kickcopy`]: one token copy whose
//! size is an exception of the copy (CR 707.9b), so it is copiable and an
//! anthem or a counter still adds to 1/1. The wrong compile (`cr_compile_kw2b`)
//! leaves the copy at the card's own size.

use super::kickcopy;
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::tokens::CopyExcept;
use gx_ir::value::Value as Num;

/// The mechanic name this module lowers.
pub const NAME: &str = "Offspring";

/// The abilities a printed offspring ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, super::super::Refusal>> {
    // Mutant: the token keeps the card's own size.
    let set_pt = if toggle::on("offspring-keeps-size") {
        None
    } else {
        Some((1, 1))
    };
    let except = CopyExcept {
        set_pt,
        ..CopyExcept::default()
    };
    kickcopy::abilities(a, NAME, false, Num::Fixed(1), except)
}
