//! `gx-front::lower::history`: what happened this turn, the one reader of an `EventHistory`: a
//! turn's, and the one count of a whole game, your casts of a commander ([`commander_casts`]).
//!
//! [`tally`] names the count a history asks for (CR 500.4): whose it is, and either a tally the
//! engine always keeps ([`Expr::TurnHistory`]) or a watch of an event over a kind of object
//! ([`Expr::Watched`], [`Expr::WatchedBy`]). Its callers only wrap the answer: [`number`] as an
//! amount, [`cond`] as a test, [`compare`] for an activation's or a static ability's own condition
//! (CR 602.5b, 611.3a), [`opponent`] for "an opponent ... this turn" (CR 102.2).
//!
//! | Event | Tally |
//! |---|---|
//! | life gained or lost (CR 119.3), damage dealt to a player by any source (CR 120.3) | points of the player, of every player, or of the opponents (every seat's less your own, CR 800.4a) |
//! | damage dealt to one permanent (CR 120.3) | its points, by any source, one player's or a kind of source ([`permanent_damaged`]) |
//! | excess damage dealt to a permanent (CR 120.10) | its controller's, as "at least one" and "none" |
//! | a card drawn (CR 121.2), a land played (CR 305.1) | the player's |
//! | a spell cast (CR 601.2i), a permanent sacrificed (CR 701.21a), a card discarded (CR 701.9a) | the players', any kind of object the shared filter reads |
//! | a token created (CR 111.2) | your own: any token, or one of four predefined kinds (CR 111.10) |
//! | a permanent entering, dying (CR 700.4), leaving (CR 603.6c) or attacking (CR 508.1a) | its controller's ([`crossing`]) |
//! | a permanent destroyed by an opponent's spell or ability (CR 701.8a) | your own ([`destroyed`]) |
//! | a card put into a graveyard (CR 404.1) or leaving one, an object put from one zone into another (CR 400.7) | its owner's |
//! | counters put on an object (CR 122.6) | the player's who puts them |
//! | a scry or a surveil (CR 701.22d, 701.25d) | the player's |
//!
//! No gain, loss or damage is of 0 points (CR 119.10, 120.8), so a history that counts the events
//! of a tally of points reads only as "at least one" (1 point or more) and "none" (0 points).
//! Any other event is `None`, and any other measure, window, player or object refuses by shape.
//!
//! [`object`] reads what one object did or had done to it this turn, as a filter of that object.
//! The turn before this one is the window of the same events ([`Expr::Earlier`]), asked only as "at
//! least one" and "none". [`last_turn`] is the count of spells cast in the turn before, [`player_did`] what a player did
//! this turn or this combat, and [`another`] "another spell" and "another creature" said of the
//! object the ability is about.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(super) mod another;
pub(super) mod object;

use std::borrow::Cow;

use super::filter::{comparison, filter, number as amount, player_set};
use super::lanes::Answer;
use super::{Refusal, args, field as at, kind, shape};
use crate::json::Value;
use gx_ir::arith::{Expr, History, Together, Turns, WatchEdge};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::{CausedBy, Cond};
use gx_ir::value::{Cmp, Value as Num};

const YOU: PlayerSet = PlayerSet::One(PlayerRef::You);
const OPPONENTS: PlayerSet = PlayerSet::Opponents(PlayerRef::You);

/// Whether member `k` of `v` is the string `want`, else the refusal `why`.
pub(super) fn is(v: &Value, k: &str, want: &str, why: &str) -> Result<(), Refusal> {
    (at(v, k).str() == Some(want))
        .then_some(())
        .ok_or_else(|| shape(why))
}

/// The arguments of the `EventHistory` `v`, or `None` for another number.
fn history(v: &Value) -> Option<&Value> {
    (kind(v) == Some("EventHistory")).then(|| args(v))
}

/// An `EventHistory` as an amount: a turn's tally, else the one count of a whole game.
pub(super) fn number(v: &Value) -> Answer<Num> {
    let h = history(v)?;
    if let Some(read) = together(h) {
        return Some(read.map(|e| expr(misread(e))));
    }
    let Some(read) = tally(h) else {
        return Some(commander_casts(h, at(h, "event").get("Filtered")?).map(expr));
    };
    Some(read.and_then(|(e, points)| {
        if matches!(e, Expr::Earlier(..)) {
            return Err(shape("history of earlier turns as a number"));
        }
        measured(h, points)?;
        Ok(expr(misread(e)))
    }))
}

fn expr(e: Expr) -> Num {
    Num::Expr(Box::new(e))
}

/// What "the spells you've cast this turn" come to together (CR 601.2i), where the measure of `h` is not
/// their number: their total or greatest mana value, or their card types.
fn together(h: &Value) -> Answer<Expr> {
    let measure = at(h, "measure");
    let p = at(h, "event").get("Spell")?;
    let rest = cast_by_you(at(p, "spells")).filter(|_| measure.str().is_none())?;
    let read = || {
        is(p, "event", "Cast", "history event")?;
        is(h, "window", "ThisTurn", "history window")?;
        if players(at(p, "players"))? != PlayerSet::All {
            return Err(shape("history players"));
        }
        let value = measure.get("Property").and_then(Value::arr);
        let what = match value.map(|v| [v.first(), v.get(1)].map(|x| x.and_then(Value::str))) {
            Some([Some("ManaValue"), Some("Sum")]) => Together::TotalValue,
            Some([Some("ManaValue"), Some("Maximum")]) => Together::GreatestValue,
            None if at(measure, "Distinct").str() == Some("CardTypes") => Together::CardTypes,
            _ => return Err(shape("history measure")),
        };
        Ok(Expr::Watched {
            edge: WatchEdge::CastOf(what),
            filter: Box::new(all(&rest)?),
        })
    };
    Some(read())
}

/// What else is said of the spells `o`, where one clause says that you cast them (CR 601.2a).
fn cast_by_you(o: &Value) -> Option<Vec<&Value>> {
    let parts = match kind(o) {
        Some("AllOf") => args(o).arr()?,
        _ => std::slice::from_ref(o),
    };
    let (mine, rest): (Vec<_>, Vec<_>) =
        (parts.iter()).partition(|f| super::cast_filter::cast_by_you(f));
    (mine.len() == 1).then_some(rest)
}

/// The casts of a commander from the command zone by the ability's controller this game
/// (CR 903.8, 601.2i): a cast counts when it is committed, so a countered one does too, and one
/// from another zone does not. Any other cast refuses by shape.
fn commander_casts(h: &Value, filtered: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisGame", "history window")?;
    let from = at(filtered, "condition");
    if kind(from) != Some("WasCastFrom") || kind(at(args(from), "object")) != Some("EventSubject") {
        return Err(shape("history cast zone"));
    }
    is(args(from), "zone", "Command", "history cast zone")?;
    let cast = at(at(filtered, "event"), "Spell");
    is(cast, "event", "Cast", "history event")?;
    let spells = at(cast, "spells");
    let players = player_set(at(cast, "players"))?;
    // "it's been cast from the command zone this game": the card itself, whose slot keeps the marker.
    if players == PlayerSet::All
        && kind(spells) == Some("SameCard")
        && kind(args(spells)) == Some("EventSubject")
    {
        return Ok(Expr::CommanderCastsOf(ObjRef::EventSubject));
    }
    let PlayerSet::One(who) = players else {
        return Err(shape("history players"));
    };
    if kind(spells) != Some("State") || args(spells).str() != Some("Commander") {
        return Err(shape("history spell filter"));
    }
    Ok(Expr::CommanderCasts(who))
}

/// The history `h` measures a tally as it is kept: points by their total, events by their number.
fn measured(h: &Value, points: bool) -> Result<(), Refusal> {
    if points && is_excess(at(at(h, "event"), "Damage")) {
        return Err(shape("history excess damage as a number"));
    }
    // The measure of a source's damage is read with the event ([`sources`]).
    if by_source(h) {
        return Ok(());
    }
    let want = if points { "TotalAmount" } else { "Occurrences" };
    is(h, "measure", want, "history measure")
}

/// A history `left` tested by `t`, or `None` when `left` is none or its test names no constant.
pub(super) fn cond(left: &Value, t: &Value) -> Answer<Cond> {
    if let Some(r) = last_turn(left, t, None) {
        return Some(r);
    }
    // CR 122.6: a test of the object the counters were put on, not a count of the turn.
    if let Some(f) = object::source(left, t) {
        return Some(f.map(|f| Cond::Is(ObjRef::Source, f)));
    }
    history(left)?;
    let (op, Ok(Num::Fixed(n))) = (
        comparison(at(args(t), "comparison")),
        amount(at(args(t), "value")),
    ) else {
        return None;
    };
    let read = match op {
        Ok(op) => compare(left, op, n)?,
        Err(e) => Err(e),
    };
    Some(read.map(|(e, op, n)| Cond::Compare(expr(e), op, Num::Fixed(n))))
}

/// The count of a history `left` and the test of it that says "`op` `n`"; `None` when `left` is no
/// history this module reads.
pub(super) fn compare(left: &Value, op: Cmp, n: i32) -> Answer<(Expr, Cmp, i32)> {
    Some(tested(history(left)?, op, n)?.map(|(e, op, n)| (misread(e), op, n)))
}

/// [`compare`] of the history's arguments, before any test-only wrong lowering.
fn tested(h: &Value, op: Cmp, n: i32) -> Answer<(Expr, Cmp, i32)> {
    Some(tally(h)?.and_then(|(e, points)| {
        // What earlier turns came to is asked as "at least one" and "none".
        let points = points || matches!(e, Expr::Earlier(..));
        if !points || at(h, "measure").str() != Some("Occurrences") {
            measured(h, points)?;
            return Ok((e, op, n));
        }
        match (op, n) {
            (Cmp::Ge, 1) | (Cmp::Gt, 0) => Ok((e, Cmp::Ge, 1)),
            (Cmp::Eq | Cmp::Le, 0) | (Cmp::Lt, 1) => Ok((e, Cmp::Eq, 0)),
            _ => Err(shape("history count")),
        }
    }))
}

/// "An opponent ... this turn" (CR 102.2): the history `left` of the player bound by `b`, tested by
/// `t`, read as your own and asked of each opponent, or with `every` of each player. A watch is read as the opponents' sum, which
/// is 1 or more exactly when one of theirs is; no other number of one opponent is read of a watch.
pub(super) fn opponent(b: i64, left: &Value, t: &Value, every: bool) -> Result<Cond, Refusal> {
    // The bound player is named once, as whose tally it is, and you are not named.
    let mut bound = Vec::new();
    let own = super::statics::asked_of(left, b, &mut bound)
        .filter(|_| bound.len() == 1)
        .ok_or_else(|| shape("history recipient"))?;
    if kind(t) != Some("Compare") {
        return Err(shape("history compare"));
    }
    let op = comparison(at(args(t), "comparison"))?;
    let Num::Fixed(n) = amount(at(args(t), "value"))? else {
        return Err(shape("history number"));
    };
    let since = crate::fields::mark();
    let read = history(&own).and_then(|h| tested(h, op, n));
    let c = match read.unwrap_or_else(|| Err(shape("history event")))? {
        (Expr::TurnHistory(YOU, h), op, n) if !every => Cond::OpponentHistory(h, op, Num::Fixed(n)),
        (Expr::Earlier(turns, of), Cmp::Ge, 1) => {
            let who = if every { PlayerSet::All } else { OPPONENTS };
            let of = match *of {
                Expr::TurnHistory(YOU, h) => Expr::TurnHistory(who, h),
                Expr::Watched { edge, filter } => Expr::WatchedBy { who, edge, filter },
                _ => return Err(shape("history recipient")),
            };
            Cond::Compare(
                expr(Expr::Earlier(turns, Box::new(of))),
                Cmp::Ge,
                Num::Fixed(1),
            )
        }
        (Expr::Watched { edge, filter }, Cmp::Ge, 1)
        | (Expr::Watched { edge, filter }, Cmp::Gt, 0)
            if matches!(
                edge,
                WatchEdge::Cast
                    | WatchEdge::Sacrificed
                    | WatchEdge::Discarded
                    | WatchEdge::CombatDamage
                    | WatchEdge::NoncombatDamage
            ) =>
        {
            let who = if every { PlayerSet::All } else { OPPONENTS };
            Cond::Compare(
                expr(Expr::WatchedBy { who, edge, filter }),
                Cmp::Ge,
                Num::Fixed(1),
            )
        }
        _ => return Err(shape("history recipient")),
    };
    crate::fields::read_rewritten(since, left, &own);
    bound.into_iter().for_each(crate::fields::read);
    Ok(c)
}

/// The count of this turn's events the history `h` names, and whether it counts points; `None` for
/// an event read elsewhere.
fn tally(h: &Value) -> Answer<(Expr, bool)> {
    let ev = at(h, "event");
    let read = match ev.get("AnyOf") {
        Some(v) => Some(any_event(v.arr()?)?),
        None if by_source(h) => {
            Some(sources(at(ev, "Damage"), at(h, "measure")).map(|e| (e, true)))
        }
        None => event(ev),
    };
    // CR 506.1: the attackers of one combat are another count, refused by its own name.
    let window = match at(at(ev, "Object"), "event").str() {
        Some("Attacks") => "attack count window",
        _ => "history window",
    };
    let read = read?;
    if at(h, "window").str() == Some("LastTurn") {
        return Some(read.and_then(|(e, points)| Ok((earlier(Turns::Last, e)?, points))));
    }
    if at(h, "window").str() == Some("ThisGame") {
        return Some(read.and_then(|(e, points)| Ok((earlier(Turns::Game, e)?, points))));
    }
    Some(is(h, "window", "ThisTurn", window).and(read))
}

/// What the count `of` of one turn came to in the turns `turns` (CR 500.1): of the seats' own rows,
/// one player's or all of a set, not of a sum.
fn earlier(turns: Turns, of: Expr) -> Result<Expr, Refusal> {
    match &of {
        // A declared attack belongs to its own player's turn, so a text that asks for "their last
        // turn" is not the one that asks for the last turn (CR 508.1): neither is read here.
        Expr::Watched { edge, .. } | Expr::WatchedBy { edge, .. }
            if *edge == WatchEdge::Attacked =>
        {
            Err(shape("history of an attack in an earlier turn"))
        }
        Expr::TurnHistory(..) | Expr::Watched { .. } | Expr::WatchedBy { .. } => {
            Ok(Expr::Earlier(turns, Box::new(of)))
        }
        _ => Err(shape("history of earlier turns")),
    }
}

/// The events of any of `v` ("scried or surveilled", "from your hand or library"): their sum, for
/// events of which no one is two: scries, surveils and moves out of zones that differ.
fn any_event(v: &[Value]) -> Answer<(Expr, bool)> {
    let mut sum = None;
    let mut seen = Vec::new();
    for ev in v {
        let (e, points) = match event(ev)? {
            Ok(r) => r,
            Err(why) => return Some(Err(why)),
        };
        let edge = match &e {
            Expr::Watched { edge, .. } | Expr::WatchedBy { edge, .. } => *edge,
            _ => return Some(Err(shape("history event"))),
        };
        let apart = match edge {
            WatchEdge::Scried | WatchEdge::Surveilled => true,
            WatchEdge::Moved { from, .. } => from.is_some(),
            _ => false,
        };
        if points || !apart || seen.contains(&edge) {
            return Some(Err(shape("history event")));
        }
        seen.push(edge);
        sum = Some(match sum {
            None => e,
            Some(s) => Expr::Add(expr(s), expr(e)),
        });
    }
    sum.map(|e| Ok((e, false)))
}

/// The count of one event `ev` of a history, as [`tally`] names it.
fn event(ev: &Value) -> Answer<(Expr, bool)> {
    let (points, read) = if let Some(p) = ev.get("Player") {
        let life = |h| points(h, at(p, "players"), at(p, "objects").is_null());
        match at(p, "event").str()? {
            "GainsLife" => (true, life(History::LifeGained)),
            "LosesLife" => (true, life(History::LifeLost)),
            "Draws" => (false, one(History::Draws, p, false)),
            "FacesDilemma" => (false, one(History::Dilemmas, p, false)),
            "PlaysLand" => (false, one(History::LandsPlayed, p, true)),
            "Sacrifices" => (false, by(WatchEdge::Sacrificed, p, "objects")),
            "CreatesToken" => (false, created(p)),
            "Scries" => (false, by(WatchEdge::Scried, p, "objects")),
            "Surveils" => (false, by(WatchEdge::Surveilled, p, "objects")),
            // CR 701.52a: any of them, and only as "at least one": the count has each Attraction once.
            "VisitsAttraction" if kind(at(p, "objects")) == Some("Any") => {
                (true, by(WatchEdge::Visited, p, "objects"))
            }
            "TurnsFaceUp" => (false, turned_up(p)),
            _ => return None,
        }
    } else if let Some(d) = ev.get("Damage") {
        (true, damaged(d))
    } else if let Some(s) = ev.get("Spell") {
        (at(s, "event").str() == Some("Cast")).then_some(())?;
        (
            false,
            but_the_first(s).unwrap_or_else(|| by(WatchEdge::Cast, s, "spells")),
        )
    } else if let Some(d) = ev.get("Discard") {
        (
            false,
            discarded(d).and_then(|()| by(WatchEdge::Discarded, d, "cards")),
        )
    } else if let Some(o) = ev.get("Object") {
        let of = at(o, "objects");
        let read = match at(o, "event").str()? {
            "Attacks" => crossing(WatchEdge::Attacked, of),
            "LeavesBattlefield" => left_battlefield(of),
            "LeavesGraveyard" => left_graveyard(of),
            _ => return None,
        };
        (false, read)
    } else if let Some(b) = ev.get("Batch") {
        (true, counters(b, at(b, "event").get("Counters")?))
    } else if let Some(a) = ev.get("Activated") {
        let of = at(a, "abilities");
        let loyalty = kind(of) == Some("OnStack") && args(of).str() == Some("Loyalty");
        loyalty.then_some(())?;
        (false, by(WatchEdge::LoyaltyActivated, a, "objects"))
    } else if let Some(t) = ev.get("Turn") {
        (at(t, "point").str() == Some("ExtraTurnBegins")).then_some(())?;
        (false, by(WatchEdge::ExtraTurnBegan, t, "objects"))
    } else {
        let moved = || ev.get("ZoneChange").map(zone_change);
        (false, destroyed(ev).or_else(moved)?)
    };
    Some(read.map(|e| (e, points)))
}

/// Every spell the player has cast this turn but the first: the casts `s` of the ability's controller
/// less one, none when there was none (CR 601.2i, 107.1b); `None` for any other spells.
fn but_the_first(s: &Value) -> Answer<Expr> {
    let but = at(s, "spells");
    let first = args(but);
    if kind(but) != Some("Not") || kind(first) != Some("NthCast") {
        return None;
    }
    let mine = players(at(s, "players")) == Ok(YOU);
    Some(nth_cast(args(first), "Turn").and_then(|f| match f {
        Filter::NthCast(of, 1) if mine && *of == Filter::Any => {
            let all = count(WatchEdge::Cast, YOU, Filter::Any)?;
            // Wrong lowering (scenario mutant): the first is counted with them.
            let but = i32::from(!crate::toggle::on("casts-with-the-first"));
            Ok(Expr::Sub(expr(all), Num::Fixed(but)))
        }
        _ => Err(shape("history spell filter")),
    }))
}

/// The counters `c` that the players it names put on objects (CR 122.6), the batch `b` being one
/// for each object: any kind or +1/+1 counters, on what the shared filter reads and, for your own,
/// on one you control as you put them.
fn counters(b: &Value, c: &Value) -> Result<Expr, Refusal> {
    let refuse = || shape("history counters");
    is(b, "per", "Subject", "history counters")?;
    is(c, "change", "Put", "history counters")?;
    if !at(b, "count").is_null() || !at(b, "including").is_null() {
        return Err(refuse());
    }
    let edge = match at(c, "kind") {
        k if k.is_null() => WatchEdge::CountersPut,
        k => match k.get("PowerToughness").and_then(Value::arr) {
            Some([p, t]) if (p.int(), t.int()) == (Some(1), Some(1)) => WatchEdge::PlusOnePut,
            _ => return Err(refuse()),
        },
    };
    // "Was put", by whoever: the count is of the player who puts, so nobody is named here.
    if at(c, "by").is_null() {
        return Err(shape("history counters put by anyone"));
    }
    let who = players(at(c, "by"))?;
    let (under, of) = clause(at(c, "objects"), "ControlledBy").map_err(|_| refuse())?;
    if of.is_empty() || !of.iter().all(|p| what(p)) || under.is_some_and(|u| u != YOU || who != YOU)
    {
        return Err(refuse());
    }
    let kind = all(&of)?;
    let of = if under.is_some() {
        Filter::AllOf(vec![kind, Filter::Controller(Relation::You)])
    } else {
        kind
    };
    count(edge, who, of)
}

/// The events `edge` counts of `who` over the objects that pass `of`: a tally the engine always
/// keeps, else a watch. Every reading of a kind of object ends here.
fn count(edge: WatchEdge, who: PlayerSet, of: Filter) -> Result<Expr, Refusal> {
    use WatchEdge as E;
    let (you, all) = (who == YOU, who == PlayerSet::All);
    let is = |f: &Filter, t| *f == Filter::Type(t);
    let kept = match (edge, &of) {
        (E::Cast, Filter::Any) => Some(History::SpellsCast),
        (E::Cast, Filter::CastFrom(Zone::Graveyard)) => Some(History::CastFromGraveyard),
        (E::Cast, Filter::Not(f)) if is(f, CardType::Creature) => {
            Some(History::NoncreatureSpellsCast)
        }
        (E::Cast, Filter::AnyOf(v)) => {
            let has = |t| v.contains(&Filter::Type(t));
            (v.len() == 2 && has(CardType::Instant) && has(CardType::Sorcery))
                .then_some(History::InstantSorcerySpellsCast)
        }
        (E::Sacrificed, Filter::Any) => Some(History::Sacrifices),
        (E::Created, Filter::Any | Filter::Token) => Some(History::TokensCreated),
        (E::LeftBattlefield, Filter::Any) => Some(History::LeftBattlefield),
        (E::LeftBattlefield, f) if you && is(f, CardType::Creature) => {
            Some(History::CreatureLeftBattlefield)
        }
        (E::Died, f) if all && is(f, CardType::Creature) => Some(History::CreaturesDied),
        (E::Died, f) if you && is(f, CardType::Creature) => Some(History::CreatureDiedControlled),
        (E::Entered, f) if you && is(f, CardType::Creature) => Some(History::CreatureEntered),
        (E::Entered, Filter::Not(f)) if you && is(f, CardType::Land) => {
            Some(History::NonlandEntered)
        }
        _ => None,
    };
    let filter = Box::new(of);
    Ok(match (kept, who) {
        (Some(_), PlayerSet::Opponents(_)) => Expr::WatchedBy { who, edge, filter },
        (Some(h), who) => Expr::TurnHistory(who, h),
        (None, YOU) => Expr::Watched { edge, filter },
        (None, who) => Expr::WatchedBy { who, edge, filter },
    })
}

/// The test-only wrong lowerings of a fixed tally (docs/hld/16-scenarios.md, "Oracle faces").
fn misread(e: Expr) -> Expr {
    use History as H;
    let on = crate::toggle::on;
    let Expr::TurnHistory(who, h) = e else {
        return e;
    };
    // Every seat's count for one player's (CR 119.3, 121.2, 701.21a, 701.8a, 700.4).
    let every = match h {
        H::LifeGained | H::LifeLost => who == YOU && on("own-life-history-every-seat"),
        H::Sacrifices => on("sacrifice-history-every-seat"),
        H::Draws => on("draw-history-every-seat"),
        H::LeftBattlefield | H::CreatureLeftBattlefield => on("left-history-every-seat"),
        H::CreatureDiedControlled => on("creature-died-under-any-control"),
        _ => false,
    };
    // One kind's count read as another's (CR 601.2i, 205.2a, 400.7, 700.4).
    let h = match h {
        H::NoncreatureSpellsCast | H::InstantSorcerySpellsCast | H::CastFromGraveyard
            if on("spell-cast-history-drops-filter") =>
        {
            H::SpellsCast
        }
        H::CreatureLeftBattlefield if on("creature-left-any-permanent") => H::LeftBattlefield,
        H::CreatureDiedControlled if every => H::CreaturesDied,
        h => h,
    };
    Expr::TurnHistory(if every { PlayerSet::All } else { who }, h)
}

/// The player or players `v` whose count is asked: one, every player, or your opponents.
fn players(v: &Value) -> Result<PlayerSet, Refusal> {
    match player_set(v)? {
        who @ (PlayerSet::One(_) | PlayerSet::All | OPPONENTS) => Ok(who),
        _ => Err(shape("history players")),
    }
}

/// The points of `h` the players `v` have this turn; `whole` when the event names no object. The
/// opponents' are every seat's less your own: a seat that left keeps its tally in both sums (CR
/// 800.4a).
fn points(h: History, v: &Value, whole: bool) -> Result<Expr, Refusal> {
    if !whole {
        return Err(shape("history life filter"));
    }
    let of = |who| Expr::TurnHistory(who, h);
    match players(v)? {
        PlayerSet::One(
            PlayerRef::You | PlayerRef::Target(_) | PlayerRef::EventSubject | PlayerRef::Bound(_),
        )
        | PlayerSet::All => players(v).map(of),
        OPPONENTS => Ok(Expr::Sub(expr(of(PlayerSet::All)), expr(of(YOU)))),
        _ => Err(shape("history players")),
    }
}

/// The count of the event `p` of one player, which names no object, or any with `any`.
fn one(h: History, p: &Value, any: bool) -> Result<Expr, Refusal> {
    let of = at(p, "objects");
    if !of.is_null() && !(any && kind(of) == Some("Any")) {
        return Err(shape("history draw filter"));
    }
    match players(at(p, "players"))? {
        who @ PlayerSet::One(_) => Ok(Expr::TurnHistory(who, h)),
        _ => Err(shape("history draw players")),
    }
}

/// The count of `edge` by the players of the event `p` over its objects, the member `of`. Each
/// player's tally asks as that player would, so "you" in it is the one who did it: the filter of
/// another player's count can't name the ability's controller.
fn by(edge: WatchEdge, p: &Value, of: &str) -> Result<Expr, Refusal> {
    let who = players(at(p, "players"))?;
    let of = at(p, of);
    if of.is_null() {
        return count(edge, who, Filter::Any);
    }
    // CR 601.2a, 112.2: whoever cast it, its caster's hand is the hand of the one asking.
    let cast = edge == WatchEdge::Cast;
    if let Some(rest) = cast_by_you(of).filter(|_| cast && who == PlayerSet::All) {
        return count(edge, YOU, all(&rest)?);
    }
    let f = super::cast_filter::with_caster_is_you(cast, || filter(of))?;
    if who != YOU && super::players::holds_word(of, "AbilityController") {
        return Err(shape("history of others names you"));
    }
    count(edge, who, f)
}

/// The permanents a player turned face up, of the event `p` (CR 116.2b, 708.7): any permanent. Of a quality no board
/// shows what it is asked of, so it refuses.
fn turned_up(p: &Value) -> Result<Expr, Refusal> {
    if !permanent(at(p, "objects")) {
        return Err(shape("history event"));
    }
    count(WatchEdge::TurnedUp, players(at(p, "players"))?, Filter::Any)
}

/// `v` says "a permanent": anything, or every permanent type in one "any of" (CR 110.4).
fn permanent(v: &Value) -> bool {
    let types = args(v).arr().unwrap_or(&[]);
    let named = |t: &str| {
        types
            .iter()
            .any(|o| kind(o) == Some("CardType") && args(o).str() == Some(t))
    };
    let all = super::chosen::PERMANENTS;
    kind(v) == Some("Any")
        || kind(v) == Some("AnyOf") && types.len() == all.len() && all.into_iter().all(named)
}

/// The tokens you created, whoever they entered under (CR 111.2).
fn created(p: &Value) -> Result<Expr, Refusal> {
    let of = at(p, "objects");
    let read = match kind(of) {
        None => of.is_null(),
        Some("Any" | "Token") => true,
        Some("Subtype") => matches!(args(of).str(), Some("Treasure" | "Food" | "Clue" | "Blood")),
        _ => false,
    };
    if !read {
        return Err(shape("history token filter"));
    }
    if players(at(p, "players"))? != YOU {
        return Err(shape("history token players"));
    }
    by(WatchEdge::Created, p, "objects")
}

/// The points of damage of the `Damage` event `d` its players were dealt (CR 120.3): any damage by
/// any source is a tally the engine always keeps, combat or other damage a watch over its source.
fn damaged(d: &Value) -> Result<Expr, Refusal> {
    is(d, "grouping", "SourceRecipient", "history grouping")?;
    if let Some(to) = at(d, "recipients").get("Objects") {
        return permanent_damaged(d, to);
    }
    if at(d, "subject").str() == Some("Source") {
        return noncombat_by(d);
    }
    is(d, "subject", "Recipient", "history event")?;
    let who = at(d, "recipients")
        .get("Players")
        .ok_or_else(|| shape("history recipient"))?;
    let edge = match at(d, "kind").str() {
        Some("Any") if at(d, "source_kind").str() == Some("Permanent") => {
            return by_permanents(d, who);
        }
        Some("Any") => {
            is(d, "source_kind", "Any", "history source")?;
            if kind(at(d, "sources")) != Some("Any") {
                return Err(shape("history source"));
            }
            return points(History::DamageTaken, who, true);
        }
        Some("Combat") => WatchEdge::CombatDamage,
        Some("Noncombat") => WatchEdge::NoncombatDamage,
        _ => return Err(shape("history event")),
    };
    // A source of combat damage is a permanent (CR 510.2), so "permanent" says nothing more there.
    let of = at(d, "sources");
    match (at(d, "source_kind").str(), edge) {
        (Some("Any"), _) | (Some("Permanent"), WatchEdge::CombatDamage) => {}
        _ => return Err(shape("history source")),
    }
    if kind(of) != Some("Any") && !source(of) {
        return Err(shape("history source"));
    }
    count(edge, players(who)?, filter(of)?)
}

/// The points of noncombat damage the sources you controlled dealt to anything (CR 120.2b), of the `Damage`
/// event `d`.
fn noncombat_by(d: &Value) -> Result<Expr, Refusal> {
    is(d, "kind", "Noncombat", "history event")?;
    is(d, "recipients", "Any", "history recipient")?;
    is(d, "source_kind", "Any", "history source")?;
    let (who, kinds) = clause(at(d, "sources"), "ControlledBy")?;
    if who != Some(YOU) || !kinds.iter().all(|k| kind(k) == Some("Any") || source(k)) {
        return Err(shape("history source"));
    }
    count(WatchEdge::NoncombatDealtBy, YOU, all(&kinds)?)
}

/// Whether the history `h` measures the sources of damage, not what was dealt it.
fn by_source(h: &Value) -> bool {
    let measure = at(h, "measure").str();
    at(h, "event").get("Damage").is_some()
        && matches!(measure, Some("DistinctSources" | "MostFromOneSource"))
}

/// The sources you controlled of the `Damage` event `d` (CR 120.4, 109.5): how many there are, or the
/// most points of one of them, as `measure` says. Any damage to anything, or combat damage to players.
fn sources(d: &Value, measure: &Value) -> Result<Expr, Refusal> {
    is(d, "grouping", "SourceRecipient", "history grouping")?;
    is(d, "subject", "Source", "history event")?;
    let (to, by) = (at(d, "recipients"), at(d, "source_kind").str());
    let players = to.get("Players").and_then(kind);
    let combat = match (at(d, "kind").str(), to.str(), players, by) {
        (Some("Any"), Some("Any"), None, Some("Any")) => false,
        // A source of combat damage is a permanent (CR 510.2).
        (Some("Combat"), None, Some("All"), Some("Any" | "Permanent")) => true,
        _ => return Err(shape("history event")),
    };
    let (who, kinds) = clause(at(d, "sources"), "ControlledBy")?;
    if who != Some(YOU) || !kinds.iter().all(|k| kind(k) == Some("Any") || source(k)) {
        return Err(shape("history source"));
    }
    Ok(Expr::DealtBy {
        combat,
        from: Box::new(all(&kinds)?),
        most: measure.str() == Some("MostFromOneSource"),
    })
}

/// The damage of the `Damage` event `d` the permanents `to` were dealt: any damage to one permanent,
/// by any source, by one player's or by some kind of source (CR 120.3), or whether permanents of a
/// kind were dealt excess damage (CR 120.10), for the players who controlled them.
fn permanent_damaged(d: &Value, to: &Value) -> Result<Expr, Refusal> {
    let of = at(d, "sources");
    is(d, "source_kind", "Any", "history source")?;
    if is_excess(d) {
        is(d, "subject", "Source", "history event")?;
        if kind(of) != Some("Any") {
            return Err(shape("history source"));
        }
        let (who, kinds) = clause(to, "ControlledBy")?;
        if !kinds.iter().all(|k| what(k)) {
            return Err(shape("history recipient"));
        }
        let who = who.unwrap_or(PlayerSet::All);
        return count(WatchEdge::ExcessDealt, who, all(&kinds)?);
    }
    is(d, "kind", "Any", "history event")?;
    is(d, "subject", "Recipient", "history event")?;
    if kind(to) != Some("SameObject") {
        return Err(shape("history recipient"));
    }
    let (by, kinds) = clause(of, "ControlledBy")?;
    let by = match by {
        None => None,
        Some(PlayerSet::One(p)) => Some(p),
        Some(_) => return Err(shape("history source")),
    };
    // "By other sources": than the permanent itself, which the watch has as its own source.
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let from = kinds.iter().map(|k| match kind(k) {
        Some("Any") => Ok(Filter::Any),
        Some("Not") if args(k) == to => {
            crate::fields::read(k);
            Ok(other.clone())
        }
        Some("Name") => filter(k),
        _ if source(k) => filter(k),
        _ => Err(shape("history source")),
    });
    let mut from = from.collect::<Result<Vec<_>, _>>()?;
    let from = match from.len() {
        0 => Filter::Any,
        1 => from.remove(0),
        _ => Filter::AllOf(from),
    };
    Ok(Expr::DealtTo {
        to: match super::filter::obj_ref(args(to))? {
            // CR 603.2: the object of an event about the source alone is the source.
            ObjRef::EventSubject if super::evsubj::own_event() => ObjRef::Source,
            o => o,
        },
        by,
        from: Box::new(from),
    })
}

/// Whether the `Damage` event `d` is of excess damage, which the watch counts by the time it is dealt
/// and not by its points.
fn is_excess(d: &Value) -> bool {
    at(d, "kind").str() == Some("Excess")
}

/// The points of any damage dealt to the players `who` by the permanents that are what `d` says: of
/// combat damage, whose source is always one (CR 510.2), and of any other by a permanent.
fn by_permanents(d: &Value, who: &Value) -> Result<Expr, Refusal> {
    let of = at(d, "sources");
    if !source(of) {
        return Err(shape("history source"));
    }
    let (who, of) = (players(who)?, filter(of)?);
    let other = Filter::AllOf(vec![Filter::Permanent, of.clone()]);
    let combat = count(WatchEdge::CombatDamage, who, of)?;
    let other = count(WatchEdge::NoncombatDamage, who, other)?;
    Ok(Expr::Add(expr(combat), expr(other)))
}

/// `v` says what a source is by its characteristics: a card type, supertype, subtype or colour, or
/// several of them.
fn source(v: &Value) -> bool {
    match kind(v) {
        Some("CardType" | "Supertype" | "Subtype" | "Color") => true,
        Some("AllOf" | "AnyOf") => args(v)
            .arr()
            .is_some_and(|a| !a.is_empty() && a.iter().all(source)),
        _ => false,
    }
}

/// The discard event `d` is one event a card (CR 701.9a), and not only of a cycling.
fn discarded(d: &Value) -> Result<(), Refusal> {
    is(d, "grouping", "Card", "history discard")?;
    is(d, "kind", "Any", "history discard")?;
    let cycled = matches!(at(d, "source_only"), Value::Bool(true));
    (!cycled)
        .then_some(())
        .ok_or_else(|| shape("history discard"))
}

/// The objects `o` without their one clause `by` ("you control", "you own"), and whose they are.
fn clause<'a>(o: &'a Value, by: &str) -> Result<(Option<PlayerSet>, Vec<&'a Value>), Refusal> {
    let parts = match kind(o) {
        Some("AllOf") => args(o).arr().unwrap_or(&[]),
        _ => std::slice::from_ref(o),
    };
    let (whose, rest): (Vec<_>, Vec<_>) = parts.iter().partition(|p| kind(p) == Some(by));
    match whose.as_slice() {
        [] => Ok((None, rest)),
        [who] => Ok((Some(players(args(who))?), rest)),
        _ => Err(shape("history zone change")),
    }
}

/// Whether the filter `f` tests the sum of the damage dealt to, or by, what it is asked of.
pub(super) fn own_damage(f: &Value) -> bool {
    let h = history(at(args(args(f)), "left")).filter(|_| kind(f) == Some("Condition"));
    h.is_some_and(|h| {
        at(h, "event").get("Damage").is_some() && at(h, "measure").str() == Some("TotalAmount")
    })
}

/// The points of damage dealt this turn to the source of the ability (CR 120.3), as a condition on a filter `f`
/// it passes: the points of one permanent, of which the filter of any candidate has no number.
pub(super) fn source_damaged(o: &Value, f: &Value) -> Answer<Cond> {
    if !own_damage(f) || kind(o) != Some("Source") {
        return None;
    }
    let c = args(f);
    let candidate = Value::Obj(vec![(
        "kind".to_owned(),
        Value::Str("Candidate".to_owned()),
    )]);
    let copy = super::players::who::renamed(c, &candidate, o);
    let since = crate::fields::mark();
    let read = super::flow::condition(&copy);
    if read.is_ok() {
        crate::fields::read_rewritten(since, c, &copy);
    }
    Some(read)
}

/// The filter every one of `parts` passes.
fn all(parts: &[&Value]) -> Result<Filter, Refusal> {
    let mut fs = parts
        .iter()
        .map(|p| filter(p))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(match fs.len() {
        0 => Filter::Any,
        1 => fs.remove(0),
        _ => Filter::AllOf(fs),
    })
}

/// The permanents `o` that crossed `edge` this turn, for the player who controlled them, as the
/// text says ("you control", "an opponent controls") or for every player. What they are is card
/// types, subtypes, token or not and one "any of"; "owned by any player" says nothing more.
pub(super) fn crossing(edge: WatchEdge, o: &Value) -> Result<Expr, Refusal> {
    let refuse = || shape("history zone change");
    let (who, mut of) = clause(o, "ControlledBy").map_err(|_| refuse())?;
    let clauses = of.len();
    of.retain(|p| kind(p) != Some("OwnedBy") || kind(args(p)) != Some("All"));
    let any_owner = of.len() < clauses;
    let who = who.unwrap_or(PlayerSet::All);
    // CR 400.7: "another", a permanent that is not the source, is asked of your entries alone.
    let clauses = of.len();
    if edge == WatchEdge::Entered && who == YOU {
        of.retain(|p| !not_source(p));
    }
    let edge = match clauses - of.len() {
        0 => edge,
        1 => WatchEdge::AnotherEntered,
        _ => return Err(refuse()),
    };
    let known = match who {
        YOU | PlayerSet::All => edge != WatchEdge::Attacked || !any_owner,
        OPPONENTS | PlayerSet::One(PlayerRef::EventSubject | PlayerRef::Bound(_)) => {
            edge != WatchEdge::Attacked
        }
        _ => false,
    };
    let unions = of.iter().filter(|p| kind(p) == Some("AnyOf")).count();
    if !known
        || unions > 1
        || (of.is_empty() && !any_owner)
        || !of.iter().all(|p| {
            what(p)
                || face_down(p) && matches!(edge, WatchEdge::Entered | WatchEdge::AnotherEntered)
        })
    {
        return Err(refuse());
    }
    // Wrong lowering (CR 708.3): a permanent that entered face up counts too.
    if crate::toggle::on("face-down-entry-not-asked") {
        of.retain(|p| !face_down(p));
    }
    // Wrong lowering (CR 508.1a): counts the creatures that entered.
    let edge = match edge {
        WatchEdge::Attacked if crate::toggle::on("attacked-count-reads-entries") => {
            WatchEdge::Entered
        }
        edge => edge,
    };
    let mut edge = edge;
    let mut fs = Vec::with_capacity(of.len());
    for p in &of {
        if let Some(another) = this_or_another(p) {
            let parts: Vec<&Value> = args(another)
                .arr()
                .unwrap_or(&[])
                .iter()
                .filter(|x| !not_source(x))
                .collect();
            // Wrong lowering (CR 400.7): "this artifact or another artifact" leaves out the source.
            if crate::toggle::on("this-or-another-leaves-out-the-source")
                && edge == WatchEdge::Entered
            {
                edge = WatchEdge::AnotherEntered;
            }
            fs.push(all(&parts)?);
            continue;
        }
        fs.push(filter(p)?);
    }
    let f = match fs.len() {
        0 => Filter::Any,
        1 => fs.remove(0),
        _ => Filter::AllOf(fs),
    };
    count(edge, who, f)
}

/// Whether `v` says "this object or another one" as the data writes it:
/// `AnyOf[AllOf[<what>, Not(SameObject(Source))], SameObject(Source)]`. Returns the
/// `AllOf` of the "another" branch (CR 700.11: the source itself, or another such permanent).
fn this_or_another(v: &Value) -> Option<&Value> {
    if kind(v) != Some("AnyOf") {
        return None;
    }
    let [a, b] = args(v).arr()? else {
        return None;
    };
    let is_source = |x: &Value| {
        kind(x) == Some("SameObject") && args(x).get("kind").and_then(Value::str) == Some("Source")
    };
    let branch = if is_source(b) {
        a
    } else if is_source(a) {
        b
    } else {
        return None;
    };
    let branch = another_branch(branch)?;
    // CR 400.7, 205.2: dropping the source branch is only right when its printed types make the
    // source the same kind of object the "another" branch asks for ("this artifact or another
    // artifact"); "this enchantment or another creature" keeps its refusal.
    source_is_named(branch).then_some(branch)
}

/// The `AllOf` of "another one" in a `this or another` union, when the rest is what [`what`] reads.
fn another_branch(x: &Value) -> Option<&Value> {
    if kind(x) != Some("AllOf") {
        return None;
    }
    let parts = args(x).arr()?;
    let ok = parts.iter().any(not_source) && parts.iter().filter(|p| !not_source(p)).all(what);
    ok.then_some(x)
}

/// Whether every condition in the "another" branch that the source itself would be held to is a
/// card type the face being lowered prints (CR 205.2). Any other kind of condition is not proved
/// from the text alone, so the union refuses.
fn source_is_named(x: &Value) -> bool {
    let Some(parts) = args(x).arr() else {
        return false;
    };
    let mut asked = parts.iter().filter(|p| !not_source(p)).peekable();
    if asked.peek().is_none() {
        return false;
    }
    asked.all(|p| {
        kind(p) == Some("CardType")
            && args(p)
                .str()
                .and_then(|n| super::filter::card_type(n).ok())
                .is_some_and(super::statics::self_is_type)
    })
}

/// `v` says "not the source".
fn not_source(v: &Value) -> bool {
    let same = args(v);
    kind(v) == Some("Not")
        && kind(same) == Some("SameObject")
        && args(same).get("kind").and_then(Value::str) == Some("Source")
}

/// `v` says "face down" (CR 708.2), the one status an entry is asked for.
fn face_down(v: &Value) -> bool {
    kind(v) == Some("State") && args(v).str() == Some("FaceDown")
}

/// `v` says what an object is: a card type, a subtype, a colour, a token, not one of these, or any of them.
fn what(v: &Value) -> bool {
    if this_or_another(v).is_some() {
        return true;
    }
    // CR 700.9: what it was as it died; a watch of another edge that can't tell refuses (`gx-compile`).
    let leaf = |v: &Value| {
        matches!(
            kind(v),
            Some("CardType" | "Subtype" | "Token" | "Color" | "Modified")
        )
    };
    let one = |v: &Value| leaf(v) || kind(v) == Some("Not") && leaf(args(v));
    match kind(v) {
        Some("AnyOf") => args(v)
            .arr()
            .is_some_and(|a| !a.is_empty() && a.iter().all(one)),
        _ => one(v),
    }
}

/// The permanents `o` that left the battlefield (CR 603.6c): any or the creatures you controlled
/// (CR 400.7), or any kind whoever controlled them.
fn left_battlefield(o: &Value) -> Result<Expr, Refusal> {
    let (who, of) = clause(o, "ControlledBy")?;
    match (
        count(
            WatchEdge::LeftBattlefield,
            who.unwrap_or(PlayerSet::All),
            all(&of)?,
        )?,
        who,
    ) {
        (e @ Expr::TurnHistory(YOU, _), Some(_)) | (e, None) => Ok(e),
        _ => Err(shape("history left filter")),
    }
}

/// The permanents you controlled that a spell or ability an opponent controlled destroyed (CR 701.8a), for such an
/// event `ev`. The watch has the opponents of the permanent's controller, so no other player's are read.
fn destroyed(ev: &Value) -> Answer<Expr> {
    let c = ev.get("Caused")?;
    let of = at(c, "event").get("Object")?;
    (at(of, "event").str() == Some("Destroyed")).then_some(())?;
    let read = || {
        let (by, is) = super::flow::cause_of(at(c, "cause"))?;
        let all = crossing(WatchEdge::DestroyedByOpponent, at(of, "objects"))?;
        let yours = matches!(all, Expr::Watched { .. });
        (yours && by == CausedBy::Opponent && is.is_empty())
            .then_some(all)
            .ok_or_else(|| shape("history cause"))
    };
    Some(read())
}

/// The cards that left your graveyard (CR 404.1, 603.10a): any card you own, or any in that zone.
fn left_graveyard(o: &Value) -> Result<Expr, Refusal> {
    let whose = match kind(o) {
        Some("OwnedBy") => Some(args(o)),
        Some("InZone") => args(o)
            .get("Players")
            .filter(|p| at(p, "zone").str() == Some("Graveyard"))
            .map(|p| at(p, "players")),
        _ => None,
    };
    match whose.map(players) {
        Some(Ok(YOU)) => Ok(Expr::TurnHistory(YOU, History::LeftGraveyard)),
        _ => Err(shape("history left graveyard")),
    }
}

/// The objects of the zone change `z`: permanents that died (CR 700.4) or entered (CR 603.6a), or
/// cards put into their owners' graveyards, from anywhere or from the battlefield (CR 404.1).
fn zone_change(z: &Value) -> Result<Expr, Refusal> {
    let (from, o) = (at(z, "from"), at(z, "objects"));
    let owned = || clause(o, "OwnedBy").and_then(|(who, of)| Ok((who, all(&of)?)));
    // Of an object that moved: what it was, by the clauses an entry or a death may ask.
    let went = || match clause(o, "OwnedBy") {
        Ok((who, of)) if of.iter().all(|p| what(p)) => Ok((who, all(&of)?)),
        _ => Err(shape("history zone change")),
    };
    match (from.str(), at(z, "to").str()) {
        (Some("Battlefield"), Some("Graveyard")) => match owned() {
            Ok((Some(YOU), Filter::Type(CardType::Creature))) => {
                Ok(Expr::TurnHistory(YOU, History::CreaturesDied))
            }
            // CR 404.1: into its owner's graveyard, whoever controlled it.
            Ok((Some(who), _)) if who != PlayerSet::All => moved(z, who, went()?.1),
            _ => crossing(WatchEdge::Died, o),
        },
        (None, Some("Battlefield")) if from.is_null() => crossing(WatchEdge::Entered, o),
        (None, Some("Graveyard")) if from.is_null() => match owned()? {
            (Some(who), of) => count(WatchEdge::PutIntoGraveyard, who, of),
            _ => Err(shape("history zone change")),
        },
        // CR 608.2h: "creatures an opponent controlled that were exiled", whoever owns them.
        (Some("Battlefield"), Some("Exile"))
            if let Ok((Some(who), of)) = clause(o, "ControlledBy")
                && of.iter().all(|p| what(p)) =>
        {
            // Wrong lowering (CR 608.2h): counted for the player who owns it.
            let edge = if crate::toggle::on("exiled-permanent-counts-for-its-owner") {
                WatchEdge::Moved {
                    from: Some(Zone::Battlefield),
                    to: Zone::Exile,
                }
            } else {
                WatchEdge::LeftTo(Zone::Exile)
            };
            count(edge, who, all(&of)?)
        }
        (_, Some("Hand" | "Graveyard" | "Exile")) => {
            let (who, of) = went()?;
            moved(z, who.unwrap_or(PlayerSet::All), of)
        }
        _ => Err(shape("history zone change")),
    }
}

/// The objects that pass `of` and moved from one zone into another as the zone change `z` says, for
/// their owners `who` (CR 400.3, 400.7). Of a permanent any of its characteristics may be asked; of
/// a card elsewhere only that it is no token (CR 111.7).
fn moved(z: &Value, who: PlayerSet, of: Filter) -> Result<Expr, Refusal> {
    let refuse = || shape("history zone change");
    let zone = |v: &Value| match v.str() {
        Some("Battlefield") => Ok(Zone::Battlefield),
        Some("Hand") => Ok(Zone::Hand),
        Some("Library") => Ok(Zone::Library),
        Some("Graveyard") => Ok(Zone::Graveyard),
        Some("Exile") => Ok(Zone::Exile),
        _ => Err(refuse()),
    };
    let from = Some(at(z, "from")).filter(|v| !v.is_null());
    let (from, to) = (from.map(zone).transpose()?, zone(at(z, "to"))?);
    let token = |f: &Filter| *f == Filter::Not(Box::new(Filter::Token));
    if from == Some(to) || from != Some(Zone::Battlefield) && of != Filter::Any && !token(&of) {
        return Err(refuse());
    }
    count(WatchEdge::Moved { from, to }, who, of)
}

/// The spells cast in the turn before this one (CR 603.4, 601.2i, 500.1), `left` tested by `t`:
/// none by any player, or with `b` two or more by the player it binds, "some player". Both ask
/// [`Expr::SpellsLastTurnMax`], the most any one player cast (a countered spell counts, a copy does
/// not, CR 707.12; 0 on the first turn). `None` when `left` asks for no spells of the turn before.
pub(super) fn last_turn(left: &Value, t: &Value, b: Option<i64>) -> Answer<Cond> {
    let h = history(left).filter(|h| at(h, "window").str() == Some("LastTurn"))?;
    let s = at(h, "event").get("Spell")?;
    let read = || {
        is(h, "measure", "Occurrences", "history measure")?;
        is(s, "event", "Cast", "history event")?;
        let who = at(s, "players");
        let bound = kind(who) == Some("One") && kind(args(who)) == Some("Bound");
        let asked = match b {
            None => kind(who) == Some("All"),
            b => bound && args(args(who)).int() == b,
        };
        if !asked || kind(at(s, "spells")) != Some("Any") {
            return Err(shape("history players"));
        }
        let (op, n) = (
            comparison(at(args(t), "comparison"))?,
            amount(at(args(t), "value"))?,
        );
        let (op, n) = match (b, op, n) {
            (None, Cmp::Eq, Num::Fixed(0)) => (Cmp::Eq, 0),
            (Some(_), Cmp::Ge, Num::Fixed(2)) | (Some(_), Cmp::Gt, Num::Fixed(1)) => (Cmp::Ge, 2),
            _ => return Err(shape("history count")),
        };
        Ok(Cond::Compare(
            expr(Expr::SpellsLastTurnMax),
            op,
            Num::Fixed(n),
        ))
    };
    Some(read())
}

/// The `PlayerDid` condition `a` of the controller: an ability of a card in a graveyard activated
/// this turn (CR 602.2, 500.4), or an attack with creatures of total power N or greater this combat
/// (CR 603.4, 508.1); `None` for any other event.
///
/// Every declared attacker is attacking when an attack trigger's event is observed, so the power is
/// tested there alone: a creature that left since, or was put onto the battlefield attacking,
/// changes nothing (CR 508.4).
pub(super) fn player_did(a: &Value) -> Answer<Cond> {
    let ev = at(a, "event");
    let (yard, power) = (
        ev.str() == Some("ActivatedGraveyardAbility"),
        ev.get("AttackedWithTotalPower"),
    );
    // CR 702.177b: an activation that has only begun counts.
    let exhaust = ev.str() == Some("ActivatedExhaust");
    if ev.str() == Some("WasDealtCombatDamage") {
        return Some(dealt_since(a));
    }
    // CR 702.29c: the number of cards cycled this turn.
    if let Some(cycled) = ev.get("Cycled").and_then(Value::arr) {
        return Some(cycled_so_many(a, cycled));
    }
    // CR 500.1, 726.2: controller held the monarch designation when the turn began.
    if ev.str() == Some("WasMonarch") {
        let read = || {
            if kind(at(a, "player")) != Some("AbilityController") {
                return Err(shape("player did player"));
            }
            is(a, "window", "ThisTurn", "player did window")?;
            Ok(Cond::Compare(
                expr(Expr::AtTurnStart(
                    gx_ir::arith::TurnStart::Monarch,
                    PlayerRef::You,
                )),
                Cmp::Ge,
                Num::Fixed(1),
            ))
        };
        return Some(read());
    }
    if let Some(done) = played(a, ev) {
        return Some(done);
    }
    if !yard && !exhaust && power.is_none() {
        return None;
    }
    let read = || {
        if kind(at(a, "player")) != Some("AbilityController") {
            return Err(shape("player did player"));
        }
        let window = if power.is_none() {
            "ThisTurn"
        } else {
            "ThisCombat"
        };
        is(a, "window", window, "player did window")?;
        let Some(power) = power else {
            let e = if exhaust {
                count(WatchEdge::ExhaustBegun, YOU, Filter::Any)?
            } else {
                Expr::TurnHistory(YOU, History::ActivatedFromGraveyard)
            };
            return Ok(Cond::Compare(expr(e), Cmp::Ge, Num::Fixed(1)));
        };
        let Some([op, n]) = power.arr() else {
            return Err(shape("player did event"));
        };
        match (comparison(op)?, amount(n)?) {
            (op, n @ Num::Fixed(_)) => Ok(attacked_with_power(op, n)),
            _ => Err(shape("player did number")),
        }
    };
    Some(read())
}

/// A land played by the ability's controller this turn from elsewhere than their hand, a card they played from
/// exile this turn (CR 305.1, 601.2a, 701.18a: to play a card is to play it as a land or to cast it), and the
/// energy they paid or lost this turn (CR 107.14); `None` for any other event `ev`.
fn played(a: &Value, ev: &Value) -> Answer<Cond> {
    let some = |e| Cond::Compare(expr(e), Cmp::Ge, Num::Fixed(1));
    let from = |edge, z| count(edge, YOU, z).map(some);
    let exile = || Filter::CastFrom(Zone::Exile);
    let lost = ev.get("PaidOrLostEnergy").and_then(Value::arr);
    let card = ev.get("PlayedFromExile");
    let land = ev.str() == Some("PlayedLandNotFromHand");
    if !land && lost.is_none() && card.is_none() {
        return None;
    }
    let read = || {
        if kind(at(a, "player")) != Some("AbilityController") {
            return Err(shape("player did player"));
        }
        is(a, "window", "ThisTurn", "player did window")?;
        if let Some(lost) = lost {
            let [op, n] = lost else {
                return Err(shape("player did event"));
            };
            let e = count(WatchEdge::EnergyLost, YOU, Filter::Any)?;
            return Ok(Cond::Compare(expr(e), comparison(op)?, amount(n)?));
        }
        let Some(card) = card else {
            let hand = Filter::CastFrom(Zone::Hand);
            return from(WatchEdge::LandPlayed, Filter::Not(Box::new(hand)));
        };
        if kind(card) != Some("Any") {
            return Err(shape("player did card"));
        }
        // CR 707.12: the copy of a card that is cast from there is no card.
        let spell = super::filter::filter(&super::anyof::spell_played(true))?;
        let cast = from(WatchEdge::Cast, spell)?;
        // Wrong lowering (CR 701.18a): only a spell cast from there was played.
        if crate::toggle::on("played-from-exile-is-cast") {
            return Ok(cast);
        }
        Ok(Cond::Any(vec![from(WatchEdge::LandPlayed, exile())?, cast]))
    };
    Some(read())
}

/// "You cycled so many cards of a kind this turn" (CR 702.29c, 603.4): the number of them, as `cycled` tests it,
/// asked of the ability's controller.
fn cycled_so_many(a: &Value, cycled: &[Value]) -> Result<Cond, Refusal> {
    let [op, n, of] = cycled else {
        return Err(shape("player did event"));
    };
    if kind(at(a, "player")) != Some("AbilityController") {
        return Err(shape("player did player"));
    }
    is(a, "window", "ThisTurn", "player did window")?;
    // Wrong lowering (CR 702.29a): a card discarded for anything else counts too.
    let edge = if crate::toggle::on("cycled-this-turn-reads-discards") {
        WatchEdge::Discarded
    } else {
        WatchEdge::Cycled
    };
    let n_of = count(edge, YOU, filter(of)?)?;
    Ok(Cond::Compare(expr(n_of), comparison(op)?, amount(n)?))
}

/// "You've been dealt combat damage since your last turn" (CR 120.3, 500.1, 510.2): in one of the
/// turns since yours ended, or in this one so far.
fn dealt_since(a: &Value) -> Result<Cond, Refusal> {
    let whose = at(a, "window").get("SinceLastTurnOf");
    if kind(at(a, "player")) != Some("AbilityController")
        || whose.and_then(kind) != Some("AbilityController")
    {
        return Err(shape("player did window"));
    }
    let now = count(WatchEdge::CombatDamage, YOU, Filter::Any)?;
    let some = |e| Cond::Compare(expr(e), Cmp::Ge, Num::Fixed(1));
    // Wrong lowering (CR 500.1): the turns before this one alone.
    let before = some(earlier(Turns::SinceTheirs, now.clone())?);
    if crate::toggle::on("since-your-turn-leaves-out-this-one") {
        return Ok(before);
    }
    Ok(Cond::Any(vec![before, some(now)]))
}

/// An attack of yours with creatures of "total power N or greater" (CR 508.3d, 603.2): the attack with one
/// or more creatures, and their power tested as they attack, never again as the ability resolves. Any
/// attackers but all creatures, and any other test of the group, refuse. `first`: only the first such attack of the turn,
/// counted whether or not the ability was there for it.
pub(super) fn attacks_as_group(
    a: &Value,
    first: bool,
) -> Result<(Cow<'static, Value>, Effect), Refusal> {
    let of = at(a, "group");
    let form = args(of);
    let says = |k: &str, want: &str| at(form, k).str() == Some(want);
    if kind(of) != Some("Term") || !says("family", "GroupFilter") || !says("form", "TotalPowerIs") {
        return Err(shape("attacks as group"));
    }
    if filter(at(a, "attackers"))? != Filter::Type(CardType::Creature) {
        return Err(shape("attacks as group attackers"));
    }
    let test = match at(form, "operands").arr() {
        Some([c]) if kind(c) == Some("Comparison") => args(c).arr(),
        _ => None,
    };
    let Some([op, n]) = test else {
        return Err(shape("attacks as group"));
    };
    // Wrong lowering (scenario mutant): the power is not asked for.
    let least = match crate::toggle::on("attack-power-not-asked") {
        true => Num::Fixed(0),
        false => amount(n)?,
    };
    let op = comparison(op)?;
    let such = Filter::Compare(Prop::Power, op, least.clone());
    let power = match attacked_with_power(op, least) {
        // Wrong lowering (scenario mutant): each such attack of the turn is heard.
        Cond::OnEvent(now) if first && !crate::toggle::on("first-group-attack-hears-each") => {
            let so_far = count(WatchEdge::AttackPower, YOU, such)?;
            let once = Cond::Compare(expr(so_far), Cmp::Eq, Num::Fixed(1));
            Cond::OnEvent(Box::new(Cond::All(vec![*now, once])))
        }
        now => now,
    };
    let obj =
        |v: Vec<(&str, Value)>| Value::Obj(v.into_iter().map(|(k, x)| (k.to_owned(), x)).collect());
    let attack = obj(vec![
        ("attackers", at(a, "attackers").clone()),
        ("by", at(a, "by").clone()),
        ("defenders", Value::Str("Any".into())),
    ]);
    let whole = obj(vec![
        ("count", Value::Null),
        ("event", obj(vec![("Attack", attack)])),
        ("including", Value::Null),
        ("per", Value::Str("Whole".into())),
    ]);
    Ok((
        Cow::Owned(obj(vec![("Batch", whole)])),
        Effect::Intervening(power),
    ))
}

fn attacked_with_power(op: Cmp, n: Num) -> Cond {
    let mut parts = vec![Filter::Permanent, Filter::Type(CardType::Creature)];
    // Wrong compile (CR 603.4, 508.1): counts every creature the controller
    // controls instead of only attacking creatures.
    if !crate::toggle::on("pack-tactics-counts-every-creature") {
        parts.push(Filter::Attacking);
    }
    parts.push(Filter::Controller(Relation::You));
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    };
    let cond = Cond::Compare(expr(Expr::Sum(Prop::Power, set)), op, n);
    // Wrong compile (CR 603.4, 508.4): drops the event-time wrapper so the
    // total power is re-checked on resolution.
    if crate::toggle::on("pack-tactics-rechecked-on-resolution") {
        cond
    } else {
        Cond::OnEvent(Box::new(cond))
    }
}

/// As a spell becomes cast, that it is the first of its player's in the game, `f` saying so of it (CR 601.2i):
/// none was cast before, in this turn or an earlier one. `None` for any other filter.
pub(super) fn first_of_game(f: &Value) -> Option<Cond> {
    let named = (kind(f) == Some("NthCast")).then(|| nth_cast(args(f), "Game"))?;
    let Ok(Filter::NthCast(of, 1)) = named else {
        return None;
    };
    let before = count(WatchEdge::Cast, YOU, *of).and_then(|n| earlier(Turns::Game, n));
    Some(Cond::Compare(expr(before.ok()?), Cmp::Eq, Num::Fixed(0)))
}

/// The controller's nth spell of a kind in a turn, or in the game (`scope`), `NthCast` (CR 601.2i): the
/// compile path reads that of a turn where a spell's cost is set.
pub(super) fn nth_cast(a: &Value, scope: &str) -> Result<Filter, Refusal> {
    is(a, "scope", scope, "nth spell cast scope")?;
    if player_set(at(a, "by"))? != YOU {
        return Err(shape("nth spell cast of another player"));
    }
    let n = at(a, "ordinal");
    let n = (kind(n) == Some("Constant"))
        .then(|| args(n).int().and_then(|n| u8::try_from(n).ok()))
        .flatten()
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("nth spell cast number"))?;
    Ok(Filter::NthCast(Box::new(filter(at(a, "spells"))?), n))
}

/// The condition of a held play permission (CR 611.2a). Of what happened this turn it may ask one thing
/// (#4402, CR 508.1a): "during any turn you attacked with a [filter]", one or more declared attackers.
pub(super) fn held(c: &Value) -> Result<Cond, Refusal> {
    let c = super::flow::condition(c)?;
    let watched =
        matches!(&c, Cond::Compare(Num::Expr(e), ..) if matches!(**e, Expr::Watched { .. }));
    if watched && !attacked(&c) {
        return Err(shape("permission in a turn something happened"));
    }
    Ok(c)
}

fn attacked(c: &Cond) -> bool {
    let Cond::Compare(Num::Expr(e), Cmp::Ge, Num::Fixed(1)) = c else {
        return false;
    };
    matches!(
        **e,
        Expr::Watched {
            edge: WatchEdge::Attacked,
            ..
        }
    )
}
