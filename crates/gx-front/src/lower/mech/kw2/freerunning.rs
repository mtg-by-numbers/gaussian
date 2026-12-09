//! Freerunning (CR 702.173a): "Freerunning [cost]" means "You may cast this
//! spell by paying [cost] rather than paying its mana cost if a player was
//! dealt combat damage this turn by an Assassin or a commander you
//! controlled."
//!
//! One printed ability lowers to a conditional alternative cost
//! (`Casting::If(Compare(TurnHistory(One(You), FreerunningDamage), Ge, 1),
//! AlternativeCost(cost))`), with the cost lowered by
//! `lower::casting::alternative` (so a cost part it does not take refuses by
//! that family's name). The wrong compile (`cr_compile_kw2b`) drops the
//! combat-damage condition, offering the freerunning cost unconditionally.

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
pub const NAME: &str = "Freerunning";

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when `name` is not freerunning.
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
        let casting = if toggle::on("freerunning-condition-dropped") {
            alt
        } else {
            Casting::If(
                Box::new(Cond::Compare(
                    Num::Expr(Box::new(Expr::TurnHistory(
                        PlayerSet::One(PlayerRef::You),
                        History::FreerunningDamage,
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
