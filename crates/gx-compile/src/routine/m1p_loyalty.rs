//! `gx-compile::routine::m1p_loyalty`: the M1P-9 lane's compile path: a
//! loyalty ability's cost (CR 606.4, 118.3) as the engine's loyalty legs.
//!
//! `+N` and `0` are a `LOYALTY_ADD` leg of `N`, `-N` a `LOYALTY_REMOVE` leg
//! of `N` (`gx-prog::spell::leg`); both legs carry the main-phase,
//! empty-stack, once-per-turn timing (CR 606.3) and the payability of a
//! negative cost (CR 606.6) in `gx-core::control::activate::costs::loyalty`.
//! An X loyalty cost and an emblem (CR 114) refuse by name.

use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_prog::spell::{Leg, leg};

/// The leg of a loyalty cost part (CR 606.4); `LoyaltyX` refuses
/// `engine:loyalty X cost`.
pub(crate) fn cost_leg(p: &CostPart) -> Result<Leg, Refusal> {
    let (kind, n) = match p {
        CostPart::Loyalty(n) if *n >= 0 => (leg::LOYALTY_ADD, n.unsigned_abs()),
        CostPart::Loyalty(n) => (leg::LOYALTY_REMOVE, n.unsigned_abs()),
        _ => return Err("engine:loyalty X cost".into()),
    };
    Ok(Leg {
        kind,
        n: u16::from(n),
        filter: gx_prog::filter::Filter::ANY,
    })
}

/// An emblem (CR 114.1): not built (the lane's seam refusal).
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p loyalty not built".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_pick_the_leg() {
        let l = cost_leg(&CostPart::Loyalty(2)).expect("plus");
        assert_eq!((l.kind, l.n), (leg::LOYALTY_ADD, 2));
        let l = cost_leg(&CostPart::Loyalty(0)).expect("zero");
        assert_eq!((l.kind, l.n), (leg::LOYALTY_ADD, 0));
        let l = cost_leg(&CostPart::Loyalty(-128)).expect("minus");
        assert_eq!((l.kind, l.n), (leg::LOYALTY_REMOVE, 128));
        assert!(cost_leg(&CostPart::LoyaltyX).is_err());
    }
}
