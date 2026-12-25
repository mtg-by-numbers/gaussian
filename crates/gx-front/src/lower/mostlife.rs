//! `gx-front::lower::mostlife`: the player set of the one whose life is the
//! greatest of all players (CR 119.1, 506.2) as an attack's defender,
//! read as [`Cond::DefenderHasMostLife`] (CR 702.105a).
//!
//! The release spells it as `Matching` over a bound player: the bound
//! player's life is equal to the maximum life of `All` players
//! (`AmongPlayers`). Exactly that shape is read, in two places: the filter of
//! an `AttackingDefender` test of the source, an intervening "if" tested again
//! as the ability resolves (CR 603.4), and the `defenders` of an `Attack`
//! event (CR 508.1, 603.2), tested once when the attack is declared like
//! dethrone's. A second shape is a condition: the controller's life above the
//! `Minimum` of the opponents' ([`than_an_opponent`]). Any other use of
//! `AmongPlayers` refuses with the rest of its kind.
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{args, kind};
use crate::json::Value;

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `p`, a player set, is exactly "the players whose life equals the
/// greatest life among all players": `Matching` with binding 0 whose
/// condition compares that bound player's life for equality with the maximum
/// life of all players.
pub fn is_most_life(p: &Value) -> bool {
    if kind(p) != Some("Matching") {
        return false;
    }
    let a = args(p);
    let c = field(a, "condition");
    if kind(c) != Some("Compare") {
        return false;
    }
    let (left, test) = (field(args(c), "left"), field(args(c), "test"));
    let bound = field(args(left), "player");
    let life_of_bound = kind(left) == Some("PlayerNumber")
        && field(args(left), "number").str() == Some("Life")
        && kind(bound) == Some("Bound")
        && args(bound).int().is_some()
        && args(bound).int() == a.get("binding").and_then(Value::int);
    let t = args(test);
    let v = field(t, "value");
    let va = args(v);
    let greatest = kind(test) == Some("Compare")
        && t.get("comparison").and_then(Value::str) == Some("Equal")
        && kind(v) == Some("AmongPlayers")
        && va.get("aggregation").and_then(Value::str) == Some("Maximum")
        && va.get("number").and_then(Value::str) == Some("Life")
        && kind(field(va, "players")) == Some("All");
    life_of_bound && greatest
}

/// "You have more life than an opponent" (CR 102.3): your life total is above the
/// lowest among your opponents, so at least one opponent has less than you. `left`
/// and `test` are a `Compare`'s two sides; any other pair is `None`.
pub fn than_an_opponent(left: &Value, test: &Value) -> Option<gx_ir::flow::Cond> {
    use gx_ir::{arith::Expr, flow::Cond, flow::Measure, value::Cmp, value::Value as Num};
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let (l, t) = (args(left), args(test));
    let v = field(t, "value");
    let va = args(v);
    let among = field(va, "players");
    let holds = kind(left) == Some("PlayerNumber")
        && field(l, "number").str() == Some("Life")
        && you(field(l, "player"))
        && field(t, "comparison").str() == Some("Greater")
        && kind(v) == Some("AmongPlayers")
        && field(va, "aggregation").str() == Some("Minimum")
        && field(va, "number").str() == Some("Life")
        && kind(among) == Some("OpponentsOf")
        && you(args(among));
    // Mutant: an opponent with as much life counts, or more.
    let measured = if crate::toggle::on("more-life-read-as-less") {
        Expr::OpponentsWithMore(Measure::Life)
    } else {
        Expr::OpponentsWithFewer(Measure::Life)
    };
    holds.then(|| Cond::Compare(Num::Expr(Box::new(measured)), Cmp::Ge, Num::Fixed(1)))
}

/// Whether the filter `f` of an `ObjectMatches` test of the source is
/// `AttackingDefender` over the most-life player set.
pub fn is_defender_filter(f: &Value) -> bool {
    kind(f) == Some("AttackingDefender") && args(f).get("Players").is_some_and(is_most_life)
}
