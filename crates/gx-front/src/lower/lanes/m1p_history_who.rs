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
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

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

fn control_event_subject(v: &Value) -> bool {
    kind(v) == Some("ControlledBy") && kind(args(v)) == Some("One") && kind(args(args(v))) == Some("EventSubject")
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
    let ev = parts.iter().filter(|p| control_event_subject(p)).count();
    let any_owner = parts.iter().any(owned_by_any);
    // Only an entry or a death is read of opponents, event subjects, or with an owner clause;
    // attacks read the controller's own or every player's declared attackers.
    if you + opp + ev > 1
        || parts.iter().filter(|p| kind(p) == Some("AnyOf")).count() > 1
        || (edge == WatchEdge::Attacked && (opp != 0 || ev != 0 || any_owner))
    {
        return Err(refuse());
    }
    let rest: Vec<&Value> = parts
        .iter()
        .filter(|p| !control(p, "One") && !control(p, "OpponentsOf") && !control_event_subject(p) && !owned_by_any(p))
        .collect();
    if (rest.is_empty() && !any_owner) || !rest.iter().all(|p| watch_part(p)) {
        return Err(refuse());
    }
    let mut fs = Vec::with_capacity(rest.len());
    for p in rest {
        fs.push(crate::lower::filter::filter(p)?);
    }
    let filter = Box::new(match fs.len() {
        0 => Filter::Any,
        1 => fs.remove(0),
        _ => Filter::AllOf(fs),
    });
    Ok(match (you, opp, ev) {
        (1, _, _) => Expr::Watched { edge, filter },
        (_, 1, _) => Expr::WatchedBy {
            who: PlayerSet::Opponents(PlayerRef::You),
            edge,
            filter,
        },
        (_, _, 1) => Expr::WatchedBy {
            who: PlayerSet::One(PlayerRef::EventSubject),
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

/// `v` is the controller or one chosen target: the players whose this-turn
/// tally an amount reads. Any other reference keeps its refusal.
pub(super) fn tally_player(v: &Value) -> Result<PlayerRef, Refusal> {
    match crate::lower::filter::player_ref(v)? {
        r @ (PlayerRef::You | PlayerRef::Target(_) | PlayerRef::EventSubject | PlayerRef::Bound(_)) => Ok(r),
        _ => Err(shape("history players")),
    }
}

/// The total this turn of a `Player` history event `p` of life gained or lost,
/// as the number the amount reads (CR 119.3, 500.4): "the amount of life they
/// lost this turn" of a target is that player's `LifeLost` tally, and the total
/// life lost by all players the every-seat sum. `None` for any other event.
pub(super) fn life_total(h: &Value, p: &Value) -> Option<Result<Expr, Refusal>> {
    let hist = match at(p, "event").str()? {
        "GainsLife" => History::LifeGained,
        "LosesLife" => History::LifeLost,
        _ => return None,
    };
    Some(life_of(h, p, hist))
}

fn life_of(h: &Value, p: &Value, hist: History) -> Result<Expr, Refusal> {
    totals(h, "history life")?;
    let players = at(p, "players");
    if !at(p, "objects").is_null() {
        return Err(shape("history life filter"));
    }
    match kind(players) {
        Some("One") => Ok(tally(PlayerSet::One(tally_player(args(players))?), hist)),
        Some("All") => Ok(tally(PlayerSet::All, hist)),
        Some("OpponentsOf") => opponents_total(args(players), hist),
        _ => Err(shape("history players")),
    }
}

fn tally(who: PlayerSet, hist: History) -> Expr {
    Expr::TurnHistory(who, hist)
}

/// The total of `hist` over the opponents of the controller: every seat's
/// tally less the controller's own (CR 102.2, 500.4). A seat that left keeps
/// its tally in both sums (CR 800.4a), so the difference is the opponents'.
fn opponents_total(of: &Value, hist: History) -> Result<Expr, Refusal> {
    if kind(of) != Some("AbilityController") {
        return Err(shape("history players"));
    }
    let side = |who| Num::Expr(Box::new(tally(who, hist)));
    Ok(Expr::Sub(side(PlayerSet::All), side(PlayerSet::One(PlayerRef::You))))
}

/// The history `h` counts a total, this turn.
fn totals(h: &Value, why: &str) -> Result<(), Refusal> {
    let is = |k: &str, want: &str| at(h, k).str() == Some(want);
    if is("measure", "TotalAmount") && is("window", "ThisTurn") {
        Ok(())
    } else {
        Err(shape(why))
    }
}

/// Validates the open `Damage` history shape (any source, any damage kind,
/// grouped by `SourceRecipient`, subject `Recipient`) and returns the
/// `recipients.Players` node.
pub(super) fn open_damage_players(d: &Value) -> Result<&Value, Refusal> {
    let open = [
        ("grouping", "SourceRecipient", "history grouping"),
        ("kind", "Any", "history event"),
        ("source_kind", "Any", "history source"),
        ("subject", "Recipient", "history event"),
    ];
    for (k, want, why) in open {
        if at(d, k).str() != Some(want) {
            return Err(shape(why));
        }
    }
    if kind(at(d, "sources")) != Some("Any") {
        return Err(shape("history source"));
    }
    at(d, "recipients")
        .get("Players")
        .ok_or_else(|| shape("history recipient"))
}

/// The damage dealt to one player this turn, from any source (CR 120.3,
/// 500.4): the grouping, kind, source and subject of the event are all the
/// open ones, and the recipient is the controller, one chosen target or the
/// controller's opponents.
pub(super) fn damage_dealt(h: &Value, d: &Value) -> Result<Expr, Refusal> {
    totals(h, "history damage")?;
    let who = open_damage_players(d)?;
    match kind(who) {
        Some("One") => Ok(tally(
            PlayerSet::One(tally_player(args(who))?),
            History::DamageTaken,
        )),
        Some("OpponentsOf") => opponents_total(args(who), History::DamageTaken),
        _ => Err(shape("history recipient")),
    }
}

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
