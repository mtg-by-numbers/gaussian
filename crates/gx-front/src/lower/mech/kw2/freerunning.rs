//! Freerunning (CR 702.173a): "Freerunning [cost]" means an alternative cost
//! to cast the spell, offered if an Assassin or a commander you controlled
//! dealt combat damage to a player this turn.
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

/// Prowl (CR 702.76a): conditional alternative cost gated on combat damage dealt to a player this
/// turn by a source under your control with any of this card's creature subtypes.
pub const PROWL: &str = "Prowl";

/// Lowers a printed Prowl ability `a` using the card's printed creature `subtypes`, or `None` when
/// `a` is not a `Mechanic::Prowl` node.
pub(crate) fn prowl(a: &Value, subtypes: &[String]) -> Option<Result<Ability, Refusal>> {
    use crate::lower::{args, kind};
    use gx_ir::arith::WatchEdge;
    use gx_ir::filter::Filter;
    let mut node = a;
    while kind(node) == Some("WithPresentation") {
        node = args(node).get("ability")?;
    }
    if kind(node) != Some("Mechanic") {
        return None;
    }
    let x = args(node);
    if x.get("mechanic").and_then(Value::str) != Some(PROWL) {
        return None;
    }
    let refused = || Some(Err(format!("engine:mechanic {PROWL}")));
    if !null(x.get("amount")) || !null(x.get("filter")) || subtypes.is_empty() {
        return refused();
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return refused();
    };
    let filter = if subtypes.len() == 1 {
        Filter::Subtype(subtypes[0].clone())
    } else {
        Filter::AnyOf(subtypes.iter().cloned().map(Filter::Subtype).collect())
    };
    Some(crate::lower::casting::alternative(cost).map(|alt| {
        let casting = if toggle::on("prowl-condition-dropped") {
            alt
        } else {
            Casting::If(
                Box::new(Cond::Compare(
                    Num::Expr(Box::new(Expr::WatchedBy {
                        who: PlayerSet::One(PlayerRef::You),
                        edge: WatchEdge::CombatDealtByPlayer,
                        filter: Box::new(filter),
                    })),
                    Cmp::Ge,
                    Num::Fixed(1),
                )),
                Box::new(alt),
            )
        };
        Ability::Casting(Box::new(casting))
    }))
}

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
