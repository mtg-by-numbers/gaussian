//! Surge (CR 702.117a): "Surge [cost]" means "You may cast this spell by paying
//! [cost] rather than paying its mana cost if you or a teammate has cast
//! another spell this turn."
//!
//! One printed ability lowers to a conditional alternative cost
//! (`Casting::If(Compare(TurnHistory(One(You), SpellsCast), Ge, 1),
//! AlternativeCost(cost))`) the way freerunning does. The format has no
//! teammate, so only the caster's own tally is read. The wrong compile
//! (`cr_keywords_4`) drops the condition, offering the surge cost always.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::casting::Casting;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The mechanic name this module lowers.
pub const NAME: &str = "Surge";

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when `name` is not surge.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != NAME {
        return None;
    }
    let refused = || Some(Err(format!("engine:mechanic {NAME}")));
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return refused();
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return refused();
    };
    Some(crate::lower::casting::alternative(cost).map(|alt| {
        let casting = if toggle::on("surge-unconditional") {
            alt
        } else {
            Casting::If(
                Box::new(Cond::Compare(
                    Num::Expr(Box::new(Expr::TurnHistory(
                        PlayerSet::One(PlayerRef::You),
                        History::SpellsCast,
                    ))),
                    Cmp::Ge,
                    Num::Fixed(1),
                )),
                Box::new(alt),
            )
        };
        Ability::Casting(Box::new(casting))
    }))
}
