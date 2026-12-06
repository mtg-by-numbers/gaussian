//! Buyback (CR 702.27a): "Buyback [cost]" means "You may pay an additional
//! [cost] as you cast this spell" and "If the buyback cost was paid, put this
//! spell into its owner's hand instead of into that player's graveyard as it
//! resolves."
//!
//! One printed ability lowers to the optional additional cost, in the kicker
//! family's shape (`lower::kicker_branch::kicker`: mana, or one sacrifice of
//! permanents with an optional mana part before it, CR 118.3), then the rider
//! ([`Casting::BuybackRider`], which names that record; the engine reads it as
//! the spell resolves, `gx-core::control::cast::origin::rider::leave`). A
//! buyback cost the kicker family does not take (a discard, life), an amount
//! or a filter on the node refuses `engine:mechanic Buyback`. The wrong
//! compile (`cr_compile_kw2b`) drops the rider, so a bought-back spell goes to
//! its owner's graveyard.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// The mechanic name this module lowers.
pub const NAME: &str = "Buyback";

/// The abilities a printed buyback ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some(NAME) {
        return None;
    }
    let refused = || format!("engine:mechanic {NAME}");
    if !null(x.get("amount")) || !null(x.get("filter")) || null(x.get("cost")) {
        return Some(Err(refused()));
    }
    Some(
        crate::lower::kicker_branch::kicker(x)
            .map_err(|_| refused())
            .map(|c| {
                let mut out = vec![Ability::Casting(Box::new(c))];
                if !toggle::on("buyback-rider-dropped") {
                    out.push(Ability::Casting(Box::new(Casting::BuybackRider)));
                }
                out
            }),
    )
}
