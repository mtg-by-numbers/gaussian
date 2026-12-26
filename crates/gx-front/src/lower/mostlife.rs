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
//! dethrone's. Two other shapes share [`life_extreme`]: the controller's life
//! above the `Minimum` of the opponents' ([`than_an_opponent`]), and the
//! `Minimum` of `All` players' life totals in `lower::arith` (`Expr::LowestLife`).
//! Any other use of `AmongPlayers` refuses with the rest of its kind.
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{args, kind};
use crate::json::Value;

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether an `AmongPlayers` life extreme asks for the greatest or the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extreme {
    /// Lowest life total (`Minimum`).
    Min,
    /// Highest life total (`Maximum`).
    Max,
}

/// Which players an `AmongPlayers` life extreme ranges over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// All players (`All`).
    All,
    /// The controller's opponents (`OpponentsOf(AbilityController)`).
    Opponents,
}

/// Parses an `AmongPlayers` node whose measure is `Life` over `All` players
/// or `OpponentsOf(AbilityController)` (CR 119.1); any other shape returns `None`.
pub fn life_extreme(v: &Value) -> Option<(Extreme, Scope)> {
    if kind(v) != Some("AmongPlayers") {
        return None;
    }
    let a = args(v);
    if field(a, "number").str() != Some("Life") {
        return None;
    }
    let ext = match field(a, "aggregation").str()? {
        "Minimum" => Extreme::Min,
        "Maximum" => Extreme::Max,
        _ => return None,
    };
    let p = field(a, "players");
    let scope = match kind(p)? {
        "All" => Scope::All,
        "OpponentsOf" if kind(args(p)) == Some("AbilityController") => Scope::Opponents,
        _ => return None,
    };
    Some((ext, scope))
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
    let greatest = kind(test) == Some("Compare")
        && t.get("comparison").and_then(Value::str) == Some("Equal")
        && life_extreme(field(t, "value")) == Some((Extreme::Max, Scope::All));
    life_of_bound && greatest
}

/// "You have more life than an opponent" (CR 102.3): your life total is above the
/// lowest among your opponents, so at least one opponent has less than you. `left`
/// and `test` are a `Compare`'s two sides; any other pair is `None`.
pub fn than_an_opponent(left: &Value, test: &Value) -> Option<gx_ir::flow::Cond> {
    use gx_ir::{arith::Expr, flow::Cond, flow::Measure, value::Cmp, value::Value as Num};
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let (l, t) = (args(left), args(test));
    let holds = kind(left) == Some("PlayerNumber")
        && field(l, "number").str() == Some("Life")
        && you(field(l, "player"))
        && field(t, "comparison").str() == Some("Greater")
        && life_extreme(field(t, "value")) == Some((Extreme::Min, Scope::Opponents));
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
