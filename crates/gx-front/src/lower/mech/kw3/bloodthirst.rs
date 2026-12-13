//! Bloodthirst N (CR 702.54a): "If an opponent was dealt damage this turn,
//! this permanent enters with N +1/+1 counters on it." A static ability that
//! is a replacement on how the permanent enters (CR 614.1c), so it lowers to
//! the face's own entry with a conditional +1/+1 amount: the test is "an
//! opponent was dealt damage this turn" ([`Cond::OpponentHistory`]), read as
//! the permanent would enter (CR 614.12). Each instance applies separately
//! (CR 702.54c); the entry stage adds the amounts of instances that share the
//! test. The wrong compile behind `gx_front::toggle` (for the scenario
//! mutants, `cr_compile_a`) drops the test, so the counters always come.
//!
//! Bloodthirst X (CR 702.54b) is not lowered: it refuses
//! `engine:mechanic BloodthirstX`.

use super::amount;
use crate::json::Value;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it. A bloodthirst with a cost, a filter
/// or no constant amount is no printed form (CR 702.54a) and refuses by name.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != "Bloodthirst" {
        return None;
    }
    let plain = null(x.get("cost")) && null(x.get("filter"));
    Some(match amount(x).filter(|_| plain) {
        Some(n) => Ok(bloodthirst(n)),
        None => Err(format!("engine:mechanic {name}")),
    })
}

/// CR 702.54a: the entry with `n` counters when an opponent was dealt damage
/// this turn.
fn bloodthirst(n: i32) -> Ability {
    // Wrong compile (`cr_702_real_a`): it enters with one counter, not N.
    let n = Num::Fixed(if toggle::on("bloodthirst-one-counter") {
        1
    } else {
        n
    });
    let amount = if toggle::on("bloodthirst-unconditional") {
        n
    } else {
        Num::When(
            Box::new(Cond::OpponentHistory(
                History::DamageTaken,
                Cmp::Ge,
                Num::Fixed(1),
            )),
            Box::new(n),
        )
    };
    Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::PlusOne, amount)],
        ..Entry::default()
    }))
}
