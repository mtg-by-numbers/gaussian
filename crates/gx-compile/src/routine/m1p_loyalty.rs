//! `gx-compile::routine::m1p_loyalty`: the M1P-9 lane's compile path: a
//! loyalty ability's cost (CR 606.4, 118.3) as the engine's loyalty legs.
//!
//! `+N` and `0` are a `LOYALTY_ADD` leg of `N`, `-N` a `LOYALTY_REMOVE` leg
//! of `N` (`gx-prog::spell::leg`); both legs carry the main-phase,
//! empty-stack, once-per-turn timing (CR 606.3) and the payability of a
//! negative cost (CR 606.6) in `gx-core::control::activate::costs::loyalty`.
//! `-X` is a `spell_legs::LOYALTY_REMOVE_X` leg: X is announced as the
//! activation begins, at most the loyalty counters, removed as the cost and
//! read by the effect (CR 606.4, 107.3a, 602.2b). An emblem (CR 114) refuses
//! by name.

use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_prog::spell::{Leg, leg};

/// The leg of a loyalty cost part (CR 606.4); `LoyaltyX` is
/// `LOYALTY_REMOVE_X` (CR 107.3a).
pub(crate) fn cost_leg(p: &CostPart) -> Result<Leg, Refusal> {
    use crate::toggle::on;
    let (mut kind, n) = match p {
        // `-X` removes one counter per X (CR 606.4, 107.3a); the wrong
        // compiles below drop it to none, which also lifts the cap.
        CostPart::LoyaltyX if on("loyalty-negative-free") => {
            (gx_prog::spell_legs::LOYALTY_REMOVE_X, 0)
        }
        CostPart::LoyaltyX => (gx_prog::spell_legs::LOYALTY_REMOVE_X, 1),
        CostPart::Loyalty(n) if *n >= 0 => (leg::LOYALTY_ADD, n.unsigned_abs()),
        // Wrong compiles (scenario mutants): a negative cost adds, or is free.
        CostPart::Loyalty(n) if on("loyalty-minus-adds") => (leg::LOYALTY_ADD, n.unsigned_abs()),
        CostPart::Loyalty(_) if on("loyalty-negative-free") => (leg::LOYALTY_ADD, 0),
        CostPart::Loyalty(n) => (leg::LOYALTY_REMOVE, n.unsigned_abs()),
        _ => return Err("compile:loyalty cost".into()),
    };
    let mut n = u16::from(n);
    // Wrong compiles: the cost moves no counter; or it moves them as a plain
    // counter cost, with no loyalty timing or once-per-turn limit.
    if on("loyalty-cost-dropped") {
        n = 0;
    } else if on("loyalty-restrictions-dropped") && kind != gx_prog::spell_legs::LOYALTY_REMOVE_X {
        let add = kind == leg::LOYALTY_ADD;
        kind = if add {
            leg::ADD_COUNTERS_SELF
        } else {
            leg::REMOVE_COUNTERS_SELF
        };
        n |= u16::from(crate::routine::counter::LOYALTY) << 8;
    }
    Ok(Leg {
        kind,
        n,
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
        let l = cost_leg(&CostPart::LoyaltyX).expect("minus X");
        assert_eq!((l.kind, l.n), (gx_prog::spell_legs::LOYALTY_REMOVE_X, 1));
    }
}
