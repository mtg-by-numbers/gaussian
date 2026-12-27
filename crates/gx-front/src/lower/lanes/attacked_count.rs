//! `gx-front::lower::lanes::attacked_count`: "you attacked with N or more
//! creatures this turn" (CR 508.1a, 500.4), a count of this turn's attacks of
//! objects the controller controls that pass a filter.
//!
//! An `EventHistory` of an `Object` event `Attacks`, measure `Occurrences`,
//! window `ThisTurn`, lowers to the controller's [`Expr::Watched`] tally of
//! declared attackers ([`WatchEdge::Attacked`]), with the objects read as
//! `m1p_history::watched` reads them. A player's attack (raid) stays with
//! `m1p_raid`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1p_history_who::watched_by;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind, shape};
use gx_ir::arith::WatchEdge;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the attack count as a number.
pub const HOOKS: Hooks = Hooks {
    number: Some(number),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `EventHistory` of objects attacking this turn; `None` for any other number.
fn number(v: &Value) -> Answer<Num> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = args(v);
    let o = at(h, "event")
        .get("Object")
        .filter(|o| at(o, "event").str() == Some("Attacks"))?;
    if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") {
        return Some(Err(shape("attack count window")));
    }
    // Wrong lowering (CR 508.1a): counts the creatures that entered.
    let edge = if crate::toggle::on("attacked-count-reads-entries") {
        WatchEdge::Entered
    } else {
        WatchEdge::Attacked
    };
    Some(watched_by(edge, at(o, "objects")).map(|e| Num::Expr(Box::new(e))))
}
