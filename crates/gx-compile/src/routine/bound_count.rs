//! `gx-compile::routine::bound_count`: a count of "[objects] they control" inside a "for each player" loop (CR 608.2c, 101.4, 109.5).
//!
//! | IR | Compiled as | CR |
//! |---|---|---|
//! | `Value::Count(Zone { filter: .. Controller(Bound(k)) .. })` in a loop at binding `k` | the same count with `Controller(TargetPlayer(s))`, `s` the loop's seat register: the count's `FOR_EACH_OBJ` skips every object the seat does not control (`routine::guards`) | 608.2c, 109.5 |
//! | `Zone { players: Some(One(Bound(k))) }` | the same with the seat register as the owner guard, on the battlefield as the controller guard | 404.1, 108.3 |
//!
//! The loop runs the body once for each seat, so the count is read again at
//! each pass, for that pass's seat (CR 608.2c). A `Relation::Bound` anywhere
//! else (a static filter, a target, a count outside a loop) keeps its
//! `engine:bound player ...` refusal.

use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;

/// `f` with the loop's player `k` read as `to`.
pub(super) fn filter(f: &Filter, k: u8, to: Relation) -> Filter {
    let rel = |x: &Relation| match x {
        Relation::Bound(b) if *b == k => to,
        other => *other,
    };
    match f {
        Filter::AllOf(v) => Filter::AllOf(v.iter().map(|x| filter(x, k, to)).collect()),
        Filter::AnyOf(v) => Filter::AnyOf(v.iter().map(|x| filter(x, k, to)).collect()),
        Filter::Not(x) => Filter::Not(Box::new(filter(x, k, to))),
        Filter::Controller(x) => Filter::Controller(rel(x)),
        Filter::Owner(x) => Filter::Owner(rel(x)),
        // CR 608.2d: "the greatest power among creatures that player controls".
        Filter::Compare(p, c, Value::Expr(e)) => match &**e {
            Expr::Most(q, s) => Filter::Compare(
                *p,
                *c,
                Value::Expr(Box::new(Expr::Most(*q, within(s, k, to)))),
            ),
            // CR 208.1: "the least power among creatures that player controls".
            Expr::Least(q, s) => Filter::Compare(
                *p,
                *c,
                Value::Expr(Box::new(Expr::Least(*q, within(s, k, to)))),
            ),
            _ => f.clone(),
        },
        other => other.clone(),
    }
}

/// `s` with the loop's player `k` read as `to` in its filter.
pub(super) fn within(s: &ObjSet, k: u8, to: Relation) -> ObjSet {
    match s {
        ObjSet::Zone {
            zone,
            players,
            filter: f,
        } => ObjSet::Zone {
            zone: *zone,
            players: *players,
            filter: filter(f, k, to),
        },
        ObjSet::MovedBefore(i, f) => ObjSet::MovedBefore(*i, Box::new(filter(f, k, to))),
        ObjSet::Union(v) => ObjSet::Union(v.iter().map(|x| within(x, k, to)).collect()),
        other => other.clone(),
    }
}

/// The relation that reads seat register `r`.
pub(super) fn to(r: u8) -> Relation {
    // Wrong compile (scenario mutant): the ability's controller's objects are
    // counted at every seat.
    if crate::toggle::on("bound-count-is-controllers") {
        Relation::You
    } else {
        Relation::TargetPlayer(r)
    }
}

/// `s` with the loop's player `k` read from seat register `r`.
pub(super) fn set(s: &ObjSet, k: u8, r: u8) -> ObjSet {
    match s {
        // CR 109.5, 110.2: a permanent is counted for the player who controls it.
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(PlayerSet::One(PlayerRef::Bound(b))),
            filter: f,
        } if *b == k => ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![filter(f, k, to(r)), Filter::Controller(to(r))]),
        },
        ObjSet::Zone {
            zone,
            players,
            filter: f,
        } => ObjSet::Zone {
            zone: *zone,
            players: players.as_ref().map(|p| super::players::set(p, k, r)),
            filter: filter(f, k, to(r)),
        },
        ObjSet::MovedBefore(i, f) => ObjSet::MovedBefore(*i, Box::new(filter(f, k, to(r)))),
        // CR 108.3, 608.2c: "the cards they discarded this way" are those they own.
        ObjSet::MovedWhere(i, f) => ObjSet::MovedWhere(*i, Box::new(filter(f, k, to(r)))),
        ObjSet::Union(v) => ObjSet::Union(v.iter().map(|x| set(x, k, r)).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_loops_own_binding_is_read() {
        let zone = |n| ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Controller(Relation::Bound(n))]),
        };
        let want = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Controller(Relation::TargetPlayer(9))]),
        };
        assert_eq!(set(&zone(0), 0, 9), want);
        assert_eq!(set(&zone(1), 0, 9), zone(1));
    }
}
