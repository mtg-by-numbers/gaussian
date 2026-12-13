//! Offspring (CR 702.175a): an optional extra cost of the spell; when it was
//! paid, the permanent makes one token copy of itself as it enters, and the
//! copy is 1/1. The optional cost is the kicker record and the trigger is built
//! in [`super::kickcopy`]: one token copy whose
//! size is an exception of the copy (CR 707.9b), so it is copiable and an
//! anthem or a counter still adds to 1/1. The wrong compile (`cr_compile_kw2b`)
//! leaves the copy at the card's own size.

use super::kickcopy;
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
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
    let mut out = kickcopy::abilities(a, NAME, false, Num::Fixed(1), except)?;
    // Wrong compile (`cr_702_real_b`): the optional cost asks for nothing.
    if toggle::on("offspring-cost-free") {
        for ab in out.iter_mut().flatten() {
            if let Ability::Casting(c) = ab
                && matches!(**c, Casting::Kicker(_))
            {
                **c = Casting::Kicker(Vec::new());
            }
        }
    }
    Some(out)
}
