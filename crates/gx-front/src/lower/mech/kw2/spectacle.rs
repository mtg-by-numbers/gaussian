//! Spectacle (CR 702.137a): "Spectacle [cost]" means "You may rather than pay
//! this spell's mana cost pay [cost] if an opponent lost life this turn."
//!
//! One printed ability lowers to a conditional alternative cost
//! (`Casting::If(Cond::OpponentHistory(History::LifeLost, Cmp::Ge, 1),
//! AlternativeCost(cost))`), with the cost lowered by
//! `lower::casting::alternative` (so a cost part it does not take refuses by
//! that family's name). The wrong compile (`cr_compile_kw2b`) drops the
//! opponent-life-lost condition, offering the spectacle cost unconditionally.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::casting::Casting;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The mechanic name this module lowers.
pub const NAME: &str = "Spectacle";

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when `name` is not spectacle.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != NAME {
        return None;
    }
    let refused = || format!("engine:mechanic {NAME}");
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Some(Err(refused()));
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return Some(Err(refused()));
    };
    Some(crate::lower::casting::alternative(cost).map(|alt| {
        let casting = if toggle::on("spectacle-unconditional") {
            alt
        } else {
            Casting::If(
                Box::new(Cond::OpponentHistory(
                    History::LifeLost,
                    Cmp::Ge,
                    Num::Fixed(1),
                )),
                Box::new(alt),
            )
        };
        Ability::Casting(Box::new(casting))
    }))
}
