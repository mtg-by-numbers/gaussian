//! `gx-front::lower::enter::sums`: an entry counter amount that is the sum of
//! two counts (CR 122.6, 614.1c, 614.12): "for each other Zombie you control
//! and each Zombie card in your graveyard".
//!
//! `Add` of two `CountObjects`, each over the cards of a graveyard the entering
//! permanent's controller owns or over the permanents of a battlefield set,
//! lowers to `Expr::Add` of the two `Value::Count`s, each as `enter::amount`
//! reads it alone. Any other sum refuses `shape:enter counter amount`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{counts_own_yard, on_battlefield};
use crate::json::Value;
use crate::lower::{Refusal, filter, shape};
use gx_ir::arith::Expr;
use gx_ir::value::Value as Num;

/// Whether `n` is the sum of two counts, each of the cards of a graveyard its
/// controller owns or of the permanents of a battlefield set (CR 122.6).
fn sums_counts(n: &Num) -> bool {
    let Num::Expr(e) = n else {
        return false;
    };
    let Expr::Add(a, b) = &**e else {
        return false;
    };
    let one = |x: &Num| matches!(x, Num::Count(_)) && (counts_own_yard(x) || on_battlefield(x));
    one(a) && one(b)
}

/// The amount `v`, an `Add`: the sum of two counts, else a refusal.
pub(super) fn amount(v: &Value) -> Result<Num, Refusal> {
    match filter::number(v) {
        Ok(n @ Num::Expr(_)) if sums_counts(&n) => Ok(n),
        _ => Err(shape("enter counter amount")),
    }
}
