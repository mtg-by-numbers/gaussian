//! `gx-front::lower::casting::measure`: "this spell costs {X} less to cast,
//! where X is ..." a measure of the permanents its caster controls (CR 601.2f,
//! 118.7a), or a number of players.
//!
//! | The amount | `Casting` | CR |
//! |---|---|---|
//! | `Aggregate`, `Maximum` or `Sum`, of power, toughness or mana value | `ReduceByValue` of `Expr::Most` or `Expr::Sum` | 208.1, 202.3 |
//! | `CountDistinct` of names, colours or basic land types | `ReduceByValue` of `Expr::Distinct` | 201.2, 105.2, 305.6 |
//! | `CountPlayers` of the caster's opponents | `ReducePerOpponent` | 102.2 |
//! | `Multiply` of a constant and a `CountDistinct` or a `CountObjects` of a zone | `ReduceByValue` of `Expr::Mul` | 107.1 |
//!
//! Any other amount keeps `shape:cost amount`.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_ir::casting::Casting;

use crate::json::Value;
use crate::lower::{Refusal, kind};

/// One uncoloured reduction counted by a measure in the table above, or `None`
/// for any other entry.
pub(super) fn reduce(r: &Value) -> Option<Result<Casting, Refusal>> {
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let a = r.get("amount")?;
    if kind(a) == Some("CountPlayers") {
        return opponents(a.get("args")?).then(|| Ok(Casting::ReducePerOpponent(vec![(None, 1)])));
    }
    (measured(a) || product(a)).then(|| super::super::filter::number(a).map(Casting::ReduceByValue))
}

/// Whether `a` measures a set of objects.
fn measured(a: &Value) -> bool {
    matches!(kind(a), Some("Aggregate" | "CountDistinct"))
}

/// Whether `a` is a constant times a number of values or of objects.
fn product(a: &Value) -> bool {
    let Some([k, n]) = a.get("args").and_then(Value::arr) else {
        return false;
    };
    kind(a) == Some("Multiply")
        && kind(k) == Some("Constant")
        && matches!(kind(n), Some("CountDistinct" | "CountObjects"))
}

/// Whether `p` is every opponent of the caster.
fn opponents(p: &Value) -> bool {
    kind(p) == Some("OpponentsOf") && p.get("args").and_then(kind) == Some("AbilityController")
}
