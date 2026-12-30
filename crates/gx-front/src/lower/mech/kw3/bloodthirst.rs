//! Bloodthirst N (CR 702.54a): it enters with N +1/+1 counters if an opponent
//! was dealt damage this turn. A static ability that
//! is a replacement on how the permanent enters (CR 614.1c), so it lowers to
//! the face's own entry with a conditional +1/+1 amount: the test is "an
//! opponent was dealt damage this turn" ([`Cond::OpponentHistory`]), read as
//! the permanent would enter (CR 614.12). Each instance applies separately
//! (CR 702.54c); the entry stage adds the amounts of instances that share the
//! test. The wrong compile behind `gx_front::toggle` (for the scenario
//! mutants, `cr_compile_a`) drops the test, so the counters always come.
//!
//! Bloodthirst X (CR 702.54b) lowers to the same entry with the amount "the
//! damage dealt to the opponents this turn" ([`Expr::TurnHistory`] over the
//! opponents), which the entry reads as their total, and 0 (no counters) when
//! none was dealt damage.

use super::amount;
use crate::json::Value;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it. A bloodthirst with a cost, a filter
/// or no constant amount is no printed form (CR 702.54a) and refuses by name.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name == "BloodthirstX" {
        let plain = null(x.get("amount")) && null(x.get("cost")) && null(x.get("filter"));
        return Some(if plain {
            Ok(bloodthirst_x())
        } else {
            Err(format!("engine:mechanic {name}"))
        });
    }
    if name != "Bloodthirst" {
        return None;
    }
    let plain = null(x.get("cost")) && null(x.get("filter"));
    Some(match amount(x).filter(|_| plain) {
        Some(n) => Ok(bloodthirst(n)),
        None => Err(format!("engine:mechanic {name}")),
    })
}

/// CR 702.54b: the entry with as many counters as the damage dealt to the
/// opponents this turn, added up.
fn bloodthirst_x() -> Ability {
    Ability::Enter(Box::new(Entry {
        counters: vec![(
            Counter::PlusOne,
            Num::Expr(Box::new(Expr::TurnHistory(
                PlayerSet::Opponents(PlayerRef::You),
                History::DamageTaken,
            ))),
        )],
        ..Entry::default()
    }))
}

/// CR 702.54a: the entry with `n` counters when an opponent was dealt damage
/// this turn.
fn bloodthirst(n: i32) -> Ability {
    Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::PlusOne, damaged(n))],
        ..Entry::default()
    }))
}

/// The counters of the bloodthirst with the mechanic arguments `x` ([`damaged`]).
pub(in crate::lower) fn given(x: &Value) -> Option<Num> {
    amount(x).map(damaged)
}

/// How many counters bloodthirst `n` puts (CR 702.54a), which is asked as the permanent enters, of a spell
/// that gained the ability too (CR 614.1c, 614.12).
fn damaged(n: i32) -> Num {
    // Wrong compile (`cr_702_real_a`): it enters with one counter, not N.
    let n = Num::Fixed(if toggle::on("bloodthirst-one-counter") {
        1
    } else {
        n
    });
    if toggle::on("bloodthirst-unconditional") {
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
    }
}
