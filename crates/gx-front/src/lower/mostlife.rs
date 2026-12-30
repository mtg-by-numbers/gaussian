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
//! dethrone's. [`compared`] reads your own measure against the least or the
//! greatest of your opponents' as the test of some opponent it is.
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{args, kind};
use crate::json::Value;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::players::Seats;
use gx_ir::value::{Cmp, Value as Num};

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
    is_most_life_of(field(a, "binding"), field(a, "condition"), PlayerSet::All)
}

/// Whether the condition `c` says that the life of the player bound by `binding` equals the greatest life
/// among the players `among`.
pub(super) fn is_most_life_of(binding: &Value, c: &Value, among: PlayerSet) -> bool {
    if kind(c) != Some("Compare") {
        return false;
    }
    let (left, test) = (field(args(c), "left"), field(args(c), "test"));
    let bound = field(args(left), "player");
    let life_of_bound = kind(left) == Some("PlayerNumber")
        && field(args(left), "number").str() == Some("Life")
        && kind(bound) == Some("Bound")
        && args(bound).int().is_some()
        && args(bound).int() == binding.int();
    let t = args(test);
    let most_life = Num::Expr(Box::new(Expr::AmongPlayers(true, Measure::Life, among)));
    let greatest = kind(test) == Some("Compare")
        && t.get("comparison").and_then(Value::str) == Some("Equal")
        && super::filter::number(field(t, "value")).is_ok_and(|n| n == most_life);
    life_of_bound && greatest
}

/// The condition that `left` compares with `right` as `op` says. Your own measure
/// against the least or the greatest of your opponents' is a test of some
/// opponent (CR 102.3, 603.4): "you have more life than an opponent" is one with
/// less than you, "an opponent has more" one with more. Any other pair is the
/// comparison itself.
pub fn compared(left: Num, op: Cmp, right: Num) -> Cond {
    let theirs = match &right {
        Num::Expr(e) => match &**e {
            Expr::AmongPlayers(greatest, m, PlayerSet::Opponents(PlayerRef::You)) => {
                Some((*greatest, m.clone()))
            }
            _ => None,
        },
        _ => None,
    };
    let yours =
        |m: &Measure| super::players::who::measure_of(left.clone()).is_ok_and(|mine| mine == *m);
    match (op, theirs) {
        (Cmp::Gt, Some((false, m))) if yours(&m) => {
            // Mutant: an opponent with as much counts, or more.
            let measured = if crate::toggle::on("more-life-read-as-less") {
                Expr::OpponentsWithMore(m)
            } else {
                Expr::OpponentsWithFewer(m)
            };
            Cond::Compare(Num::Expr(Box::new(measured)), Cmp::Ge, Num::Fixed(1))
        }
        (Cmp::Lt, Some((true, m))) if yours(&m) => Cond::OpponentHasMore(m),
        _ => every_opponent_none(&left, op, &right).unwrap_or(Cond::Compare(left, op, right)),
    }
}

/// "Your opponents control no X": as many opponents as there are, each controlling none, is a count
/// of what your opponents control (CR 102.3, 109.5), or `None` for any other comparison.
fn every_opponent_none(left: &Num, op: Cmp, right: &Num) -> Option<Cond> {
    let opponents = Expr::Players(PlayerSet::Opponents(PlayerRef::You));
    let (Num::Expr(l), Cmp::Eq, Num::Expr(r)) = (left, op, right) else {
        return None;
    };
    let Expr::PlayersWho(w) = &**l else {
        return None;
    };
    let Cond::Not(some) = &w.cond else {
        return None;
    };
    let Cond::Compare(Num::Count(s), Cmp::Ge, n @ Num::Fixed(1)) = &**some else {
        return None;
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(all),
    } = &**s
    else {
        return None;
    };
    let whose = Filter::Controller(Relation::Bound(w.binding));
    let rest: Vec<Filter> = all.iter().filter(|f| **f != whose).cloned().collect();
    if **r != opponents || w.seats != Seats::Opponents || rest.len() + 1 != all.len() {
        return None;
    }
    let theirs = [rest, vec![Filter::Controller(Relation::Opponent)]].concat();
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(theirs),
    };
    Some(Cond::Compare(Num::Count(Box::new(set)), Cmp::Lt, n.clone()))
}

/// Whether the filter `f` of an `ObjectMatches` test of the source is
/// `AttackingDefender` over the most-life player set.
pub fn is_defender_filter(f: &Value) -> bool {
    kind(f) == Some("AttackingDefender") && args(f).get("Players").is_some_and(is_most_life)
}
