//! `gx-front::lower::lanes::fam_records`: the counts of what happened this turn that name one
//! object of the count (CR 601.2i, 500.4).
//!
//! | Release | IR |
//! |---|---|
//! | `NthCast { by: One(AbilityController), ordinal: n, scope: Turn, spells: f }` | [`Filter::NthCast`]: the controller's nth spell of a kind in a turn |
//!
//! Another player's casts, a count over the game or an ordinal that is no constant of 1 or more
//! refuses by shape. The other counts are the watches of an event of the turn ([`counted`],
//! [`WatchEdge`]), which `m1p_history` asks for: cards
//! discarded, permanents of a kind sacrificed and cards of a kind put into a graveyard.
//! The compile path reads the filter where a spell's cost is set
//! (`gx_compile::costred`) and refuses it by name at every other site.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1p_history::{at, history_players, is};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &["CastScope::Turn", "ObjectFilter::NthCast"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    filter: Some(nth_cast),
    ..Hooks::NONE
};

/// The number of the events of the turn's history `h` that a watch counts, or `None` for an event
/// another lane reads.
pub(super) fn counted(h: &Value) -> Answer<Expr> {
    let d = at(h, "event").get("Discard")?;
    Some(discarded(d).and_then(|f| count(h, WatchEdge::Discarded, at(d, "players"), f)))
}

/// The permanents of one kind that the players of the event `p` sacrificed this turn (CR 701.21a).
pub(super) fn sacrificed(h: &Value, p: &Value) -> Result<Expr, Refusal> {
    count(h, WatchEdge::Sacrificed, at(p, "players"), filter(at(p, "objects"))?)
}

/// The players whose cards the objects `o` are ("owned by you", "owned by any player") and the
/// kind of card, or `None` without one owner clause or with an object this lane does not lower.
pub(super) fn owned(o: &Value) -> Option<(PlayerSet, Filter)> {
    let parts: &[Value] = match kind(o) {
        Some("AllOf") => args(o).arr()?,
        _ => std::slice::from_ref(o),
    };
    let (own, rest): (Vec<_>, Vec<_>) = parts.iter().partition(|p| kind(p) == Some("OwnedBy"));
    let [who] = own.as_slice() else { return None };
    let who = history_players(args(who)).ok()?;
    let mut fs = Vec::with_capacity(rest.len());
    for p in rest {
        fs.push(filter(p).ok()?);
    }
    Some((who, match fs.len() {
        0 => Filter::Any,
        1 => fs.remove(0),
        _ => Filter::AllOf(fs),
    }))
}

/// This turn's count of the cards `o` put into their owners' graveyards from anywhere (CR 404.1).
pub(super) fn put_into_graveyard(o: &Value) -> Result<Expr, Refusal> {
    let (who, filter) = owned(o).ok_or_else(|| shape("history zone change"))?;
    let (edge, filter) = (WatchEdge::PutIntoGraveyard, Box::new(filter));
    Ok(match who {
        PlayerSet::One(PlayerRef::You) => Expr::Watched { edge, filter },
        who => Expr::WatchedBy { who, edge, filter },
    })
}

/// The kind of card a discard event `d` names, one event a card (CR 701.9a). One that is only a
/// cycling, or that counts the players' discards and not the cards, refuses.
pub(super) fn discarded(d: &Value) -> Result<Filter, Refusal> {
    is(d, "grouping", "Card", "history discard")?;
    is(d, "kind", "Any", "history discard")?;
    if matches!(at(d, "source_only"), Value::Bool(true)) {
        return Err(shape("history discard"));
    }
    filter(at(d, "cards"))
}

/// This turn's count of the events of `edge` that `f` passes, for the players `who`.
fn count(h: &Value, edge: WatchEdge, who: &Value, f: Filter) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    let filter = Box::new(f);
    Ok(match history_players(who)? {
        PlayerSet::One(PlayerRef::You) => Expr::Watched { edge, filter },
        who => Expr::WatchedBy { who, edge, filter },
    })
}

/// One `NthCast` filter; `None` for every other kind.
fn nth_cast(v: &Value) -> Answer<Filter> {
    (kind(v) == Some("NthCast")).then(|| nth_of(args(v)))
}

fn nth_of(a: &Value) -> Result<Filter, Refusal> {
    let at = |k: &str| at(a, k);
    if at("scope").str() != Some("Turn") {
        return Err(shape("nth spell cast scope"));
    }
    if player_set(at("by"))? != PlayerSet::One(PlayerRef::You) {
        return Err(shape("nth spell cast of another player"));
    }
    let n = (kind(at("ordinal")) == Some("Constant"))
        .then(|| args(at("ordinal")).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("nth spell cast number"))?;
    Ok(Filter::NthCast(Box::new(filter(at("spells"))?), n))
}
