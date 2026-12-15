//! `gx-front::lower::lanes::m1p_history_who`: "a [filter] entered (died) this
//! turn", whose control the text states or leaves open (#4400, CR 603.4,
//! 608.2h, 700.4).
//!
//! The objects are card types, subtypes, token or not and at most one "any
//! of", with a controller clause: "you control" is the controller's own tally
//! ([`Expr::Watched`]), "an opponent controls" the opponents' and none the
//! every-player tally ([`Expr::WatchedBy`]). A clause "owned by any player"
//! says nothing more and is left out; an owner of one player, a name, a
//! power, a state or another controller refuses by shape.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

/// The parser kinds this lane lowers: none of its own (`m1p_history` calls it).
pub const KINDS: &[&str] = &[];

/// This lane has no hooks.
pub const HOOKS: Hooks = Hooks::NONE;

/// `v` is `ControlledBy` of the set `who` of the ability's controller.
fn control(v: &Value, who: &str) -> bool {
    kind(v) == Some("ControlledBy")
        && kind(args(v)) == Some(who)
        && kind(args(args(v))) == Some("AbilityController")
}

/// `v` is `OwnedBy(All)`.
fn owned_by_any(v: &Value) -> bool {
    kind(v) == Some("OwnedBy") && kind(args(v)) == Some("All")
}

/// `v` is one card type, subtype or token test, or the negation of one.
fn watch_leaf(v: &Value) -> bool {
    match kind(v) {
        Some("CardType" | "Subtype") => args(v).str().is_some(),
        Some("Token") => true,
        Some("Not") => matches!(kind(args(v)), Some("CardType" | "Subtype" | "Token")),
        _ => false,
    }
}

/// `v` is a [`watch_leaf`] or one `AnyOf` of them.
fn watch_part(v: &Value) -> bool {
    match kind(v) {
        Some("AnyOf") => args(v).arr().is_some_and(|a| !a.is_empty() && a.iter().all(watch_leaf)),
        _ => watch_leaf(v),
    }
}

/// The controller's own watch of `edge` (CR 109.4): "you control", for the
/// attack tally and the callers that take no other controller.
pub(super) fn watched(edge: WatchEdge, o: &Value) -> Result<Expr, Refusal> {
    let parts = args(o).arr().unwrap_or(&[]);
    if kind(o) != Some("AllOf") || !parts.iter().any(|p| control(p, "One")) {
        return Err(shape("history zone change"));
    }
    watched_by(edge, o)
}

/// The watch of `edge` over the objects `o`, for the players their controller
/// clause names; the clause "you control" gives [`Expr::Watched`].
pub(super) fn watched_by(edge: WatchEdge, o: &Value) -> Result<Expr, Refusal> {
    let refuse = || shape("history zone change");
    let parts: &[Value] = match kind(o) {
        Some("AllOf") => args(o).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(o),
    };
    let who = |w| parts.iter().filter(|p| control(p, w)).count();
    let (you, opp) = (who("One"), who("OpponentsOf"));
    let any_owner = parts.iter().any(owned_by_any);
    // Only an entry or a death is read of a player other than the controller,
    // and the owner's clause is read with no more than that.
    if you + opp > 1
        || parts.iter().filter(|p| kind(p) == Some("AnyOf")).count() > 1
        || (edge == WatchEdge::Attacked && (you != 1 || any_owner))
    {
        return Err(refuse());
    }
    let rest: Vec<&Value> = parts
        .iter()
        .filter(|p| !control(p, "One") && !control(p, "OpponentsOf") && !owned_by_any(p))
        .collect();
    if rest.is_empty() || !rest.iter().all(|p| watch_part(p)) {
        return Err(refuse());
    }
    let mut fs = Vec::with_capacity(rest.len());
    for p in rest {
        fs.push(crate::lower::filter::filter(p)?);
    }
    let filter = Box::new(if fs.len() == 1 { fs.remove(0) } else { Filter::AllOf(fs) });
    Ok(match (you, opp) {
        (1, _) => Expr::Watched { edge, filter },
        (_, 1) => Expr::WatchedBy {
            who: PlayerSet::Opponents(PlayerRef::You),
            edge,
            filter,
        },
        _ => Expr::WatchedBy {
            who: PlayerSet::All,
            edge,
            filter,
        },
    })
}
