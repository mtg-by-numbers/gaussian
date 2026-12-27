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
//! The other watches of an event of the turn are here too ([`counted`], [`sacrificed`],
//! [`put_into_graveyard`]), and the controller's nth spell of a kind in a turn
//! ([`Filter::NthCast`], CR 601.2i): the compile path reads it where a spell's cost is set.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::m1p_history::{any_object, history_players, is};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers: none of its own (`kinds::LOWERED` lists them).
pub const KINDS: &[&str] = &[];

/// This lane's hook: the filters of how or as which a spell was cast.
pub const HOOKS: Hooks = Hooks {
    filter: Some(cast_as),
    ..Hooks::NONE
};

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

// fam-records

/// The number of the events of the turn's history `h` that a watch counts, or `None` for an event
/// another lane reads.
pub(super) fn counted(h: &Value) -> Answer<Expr> {
    if let Some(o) = at(h, "event").get("Object") {
        if at(o, "event").str() == Some("Attacks") {
            return Some(attacked(h, at(o, "objects")));
        }
        // A permanent of any kind, and one that a player controlled, keep their fixed tallies.
        let of = at(o, "objects");
        let parts = if kind(of) == Some("AllOf") { args(of).arr()? } else { std::slice::from_ref(of) };
        let kept = any_object(of) || parts.iter().any(|p| kind(p) == Some("ControlledBy"));
        let left = at(o, "event").str() == Some("LeavesBattlefield") && !kept;
        return left.then(|| left_battlefield(h, of));
    }
    let d = at(h, "event").get("Discard")?;
    Some(discarded(d).and_then(|f| count(h, WatchEdge::Discarded, at(d, "players"), f)))
}

/// The creatures `o` declared as attackers this turn (CR 508.1a, 500.4). A player's attack stays
/// with `m1p_raid`.
fn attacked(h: &Value, o: &Value) -> Result<Expr, Refusal> {
    if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("attack count window"));
    }
    // Wrong lowering (CR 508.1a): counts the creatures that entered.
    let wrong = crate::toggle::on("attacked-count-reads-entries");
    watched_by(if wrong { WatchEdge::Entered } else { WatchEdge::Attacked }, o)
}

/// The permanents of the kind `o` that left the battlefield this turn, whoever controlled them
/// (CR 603.6c).
fn left_battlefield(h: &Value, o: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    let (edge, filter) = (WatchEdge::LeftBattlefield, Box::new(filter(o)?));
    Ok(Expr::WatchedBy { who: PlayerSet::All, edge, filter })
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

/// One `NthCast` filter, or a spell cast for its warp cost (CR 702.185a); `None` for every other.
fn cast_as(v: &Value) -> Answer<Filter> {
    if kind(v) == Some("State") && args(v).str() == Some("Warped") {
        return Some(Ok(Filter::Warped));
    }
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
