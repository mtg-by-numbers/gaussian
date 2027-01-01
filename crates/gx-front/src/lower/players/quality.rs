//! `gx-front::lower::players::quality`: the players a target may name (CR 115.1, 601.2c): "target
//! player who ...", "another target player", "target opponent whose turn it is".
//!
//! | Set | Reads as |
//! |---|---|
//! | the opponents of the controller, or every other player | [`Players::Opponents`] |
//! | every player other than an earlier target | "another target", as for an object |
//! | every player other than one more | [`Quality::Not`] |
//! | the active player | [`Quality::Active`] |
//! | a `Matching` of a measure against another player's | [`Quality::Than`], by [`who::measure_of_both`] |
//! | the same `AtAnnouncement`, or with a number added to the other player's | its `announced`, its `lead` |
//! | a `Matching` of a measure of at least a number | [`Quality::AtLeast`] |
//! | a `Matching` of a largest group that shares a creature type | [`Quality::Alike`] |
//! | a `Matching` of a life equal to the greatest among the opponents of the controller | [`Quality::MostLife`], by [`mostlife`] |
//! | a `Matching` of a state of the player | [`Quality::Poisoned`], [`Quality::Monarch`] |
//! | a `Matching` of a history of this turn | [`Quality::Attacked`], [`Quality::LostLife`], [`Quality::DamagedBySource`] |
//! | a `Matching` of "attacked you during their last turn" | [`Quality::AttackedInTheirTurn`] |
//!
//! The conditions on a defending or attacking player are read here too ([`matching`]; CR 508.1c, 509.1b).
//!
//! An `Intersection` asks all of its members. Any other set refuses `shape:player target`.

use super::super::filter::{comparison, player_ref, target_index};
use super::{dealt, who};
use crate::json::Value;
use crate::lower::{Refusal, args, flow, kind, mostlife, shape};
use gx_ir::arith::{DistinctProp, Expr, History};
use gx_ir::effect::Players;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::players::{Quality, Than};
use gx_ir::value::{Cmp, Value as Num};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `ControlledBy(Matching(b, cond))` on a permanent filter: a controller who is a possible
/// defending player (CR 506.2, 508.1b) or who controls at least/at most N battlefield permanents
/// matching a filter (CR 109.4, 611.3a). `None` for any other set.
pub(in crate::lower) fn controlled_by(set: &Value) -> Option<Result<Filter, Refusal>> {
    if kind(set) != Some("Matching") {
        return None;
    }
    let m = args(set);
    let (b, cond) = (at(m, "binding"), at(m, "condition"));
    if kind(cond) == Some("PlayerState") {
        return Some(matching(b, cond).map(|q| Filter::Player(Box::new(q))));
    }
    let (f, op, n) = crate::fields::attempt(|| who::bound_player_count(b, cond).ok().flatten())?;
    let gx_ir::value::Value::Fixed(n) = n else {
        return None;
    };
    let count = u8::try_from(n).ok().filter(|&n| n <= 127)?;
    let filter = strip_bf_you(f)?;
    Some(Ok(Filter::ControllerHas {
        cmp: op,
        count,
        filter: Box::new(filter),
    }))
}

/// Strips `Zone(Battlefield)` and `Controller(You)` from a `who::counted` filter, leaving the
/// permanent's own filter (type or subtype). `None` for any other zone.
fn strip_bf_you(f: Filter) -> Option<Filter> {
    use gx_ir::filter::{Relation, Zone};
    let mut bf = false;
    let mut kept = Vec::new();
    let mut stack = vec![f];
    while let Some(x) = stack.pop() {
        match x {
            Filter::AllOf(xs) => stack.extend(xs.into_iter().rev()),
            Filter::Zone(Zone::Battlefield) => bf = true,
            Filter::Controller(Relation::You) | Filter::Permanent | Filter::Any => {}
            other => kept.push(other),
        }
    }
    if !bf {
        return None;
    }
    Some(match kept.len() {
        0 => Filter::Any,
        1 => kept.remove(0),
        _ => Filter::AllOf(kept),
    })
}

/// The players of the set `set` as a target: whether they are opponents, and what else is asked.
pub(in crate::lower) fn target(set: &Value) -> Result<(Players, Filter), Refusal> {
    let members = match kind(set) {
        Some("Intersection") => args(set).arr().ok_or_else(|| shape("player target"))?,
        _ => std::slice::from_ref(set),
    };
    let (mut players, mut asked) = (Players::All, Vec::new());
    for m in members {
        match member(m)? {
            Some(Filter::Any) => {}
            Some(f) => asked.push(f),
            None => players = Players::Opponents,
        }
    }
    let filter = match asked.len() {
        0 => Filter::Any,
        1 => asked.remove(0),
        _ => Filter::AllOf(asked),
    };
    Ok((players, filter))
}

/// What one set asks of a player; `None` for an opponent of the controller.
fn member(m: &Value) -> Result<Option<Filter>, Refusal> {
    if kind(m) == Some("AtAnnouncement") {
        // CR 601.2c, 608.2b: only a comparison is read as of the moment the target is chosen.
        return match member(args(m))? {
            Some(Filter::Player(q)) => match *q {
                Quality::Than(x) => Ok(Some(Filter::Player(Box::new(Quality::Than(Than {
                    announced: true,
                    ..x
                }))))),
                _ => Err(shape("player target")),
            },
            _ => Err(shape("player target")),
        };
    }
    let a = args(m);
    let quality = match (kind(m), kind(a)) {
        (Some("All"), _) => return Ok(Some(Filter::Any)),
        // CR 102.3: in a free-for-all game every other player is an opponent.
        (Some("OpponentsOf" | "OthersThan"), Some("AbilityController")) => return Ok(None),
        (Some("OpponentsOf" | "OthersThan"), Some("Target")) => {
            let first = Filter::SameObject(ObjRef::Target(target_index(args(a))?));
            return Ok(Some(Filter::Not(Box::new(first))));
        }
        (Some("OpponentsOf" | "OthersThan"), _) => Quality::Not(player_ref(a)?),
        (Some("One"), Some("Active")) => Quality::Active,
        (Some("Matching"), _) => matching(at(a, "binding"), at(a, "condition"))?,
        _ => return Err(shape("player target")),
    };
    Ok(Some(Filter::Player(Box::new(quality))))
}

/// The quality `cond` of the player bound by `binding`.
pub(in crate::lower) fn matching(binding: &Value, cond: &Value) -> Result<Quality, Refusal> {
    let refused = || shape("player target");
    let (a, b) = (args(cond), binding.int().ok_or_else(refused)?);
    let (left, test) = (at(a, "left"), at(a, "test"));
    if kind(cond) == Some("PlayerState") {
        let whose = at(a, "player");
        return match at(a, "state").str() {
            _ if kind(whose) != Some("Bound") || args(whose).int() != Some(b) => Err(refused()),
            Some("Poisoned") => Ok(Quality::Poisoned),
            Some("Monarch") => Ok(Quality::Monarch),
            Some("PossibleDefender") => Ok(Quality::PossibleDefender),
            _ => Err(refused()),
        };
    }
    if kind(cond) == Some("PlayerDid") {
        return attacked_you(a, b)
            .then_some(Quality::AttackedInTheirTurn(PlayerRef::You))
            .ok_or_else(refused);
    }
    if kind(cond) != Some("Compare") {
        return Err(refused());
    }
    let theirs = PlayerSet::Opponents(PlayerRef::You);
    if mostlife::is_most_life_of(binding, cond, theirs) {
        return Ok(Quality::MostLife);
    }
    if kind(left) == Some("LargestSharedGroup") {
        return alike(cond, b);
    }
    if kind(left) != Some("EventHistory") {
        return compared(b, cond);
    }
    let h = args(left);
    if at(h, "event").get("Damage").is_some() {
        return dealt::by_source(h, test).map(Quality::DamagedBySource);
    }
    if attacked(h, b) && dealt::at_least_one(test).is_ok() {
        return Ok(Quality::Attacked);
    }
    let own = who::unbound(cond, b);
    let since = crate::fields::mark();
    let lost = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::LifeLost);
    if flow::condition(&own)? != Cond::Compare(Num::Expr(Box::new(lost)), Cmp::Ge, Num::Fixed(1)) {
        return Err(refused());
    }
    crate::fields::read_rewritten(since, cond, &own);
    Ok(Quality::LostLife)
}

/// "Controls three or more creatures that share a creature type" (CR 205.3m), of the player bound by `b`.
fn alike(cond: &Value, b: i64) -> Result<Quality, Refusal> {
    let own = who::unbound(cond, b);
    let since = crate::fields::mark();
    let read = flow::condition(&own)?;
    let Cond::Compare(Num::Expr(e), Cmp::Ge, Num::Fixed(n)) = read else {
        return Err(shape("player target"));
    };
    let Expr::LargestGroup(of, DistinctProp::CreatureTypes) = *e else {
        return Err(shape("player target"));
    };
    let n = u8::try_from(n).map_err(|_| shape("player target"))?;
    crate::fields::read_rewritten(since, cond, &own);
    Ok(Quality::Alike(who::counted(&of)?, n))
}

/// The comparison `cond` without the number added to its right side or taken from it, and that
/// number: 0 for none.
fn without_lead(cond: Value) -> Option<(Value, i8)> {
    let value = at(args(at(args(&cond), "test")), "value").clone();
    let sign = match kind(&value) {
        Some("Add") => 1,
        Some("Subtract") => -1,
        _ => return Some((cond, 0)),
    };
    let [than, n] = args(&value).arr()? else {
        return None;
    };
    let n = (kind(n) == Some("Constant")).then(|| args(n).int())??;
    let n = i8::try_from(n).ok().filter(|n| *n > 0)?;
    Some((who::renamed(&cond, &value, than), sign * n))
}

/// The quality of the comparison `cond` of a measure of the player bound by `b`: with a number, or
/// with the same measure of another player, on either side.
fn compared(b: i64, cond: &Value) -> Result<Quality, Refusal> {
    let refused = || shape("player target");
    let test = at(args(cond), "test");
    let op = comparison(at(args(test), "comparison"))?;
    if kind(test) != Some("Compare") {
        return Err(refused());
    }
    if kind(at(args(test), "value")) == Some("Constant") {
        let n = args(at(args(test), "value")).int();
        let n = n.and_then(|n| u8::try_from(n).ok()).ok_or_else(refused)?;
        let left = at(args(cond), "left");
        let own = who::unbound(left, b);
        if op != Cmp::Ge || own == *left {
            return Err(refused());
        }
        let since = crate::fields::mark();
        let by = who::measure_of(super::super::filter::number(&own)?)?;
        crate::fields::read_rewritten(since, left, &own);
        return Ok(Quality::AtLeast(by, n));
    }
    let (other, asked) = against(cond)?;
    let (asked, lead) = without_lead(asked).ok_or_else(refused)?;
    // "At least two more", "at least two fewer": a tie passes only beside a lead.
    if !matches!(
        (op, lead),
        (Cmp::Gt | Cmp::Lt, 0) | (Cmp::Ge, 1..) | (Cmp::Le, ..=-1)
    ) {
        return Err(refused());
    }
    // Scoped wrong compile (CR 601.2c): "at least two more" is as many or more.
    let lead = if crate::toggle::on("player-lead-ignored") {
        0
    } else {
        lead
    };
    let since = crate::fields::mark();
    let (left, right) = (
        at(args(&asked), "left"),
        at(args(at(args(&asked), "test")), "value"),
    );
    // The bound player is on one side, the other player on the other.
    let bound_left = who::unbound(left, b) != *left;
    let (theirs, others, cmp) = match op {
        _ if bound_left => (left, right, op),
        Cmp::Gt => (right, left, Cmp::Lt),
        Cmp::Lt => (right, left, Cmp::Gt),
        _ => return Err(refused()),
    };
    let by = who::measure_of_both(b, theirs, others)?;
    crate::fields::read_rewritten(since, cond, &asked);
    Ok(Quality::Than(Than {
        by,
        cmp,
        other,
        lead,
        announced: false,
    }))
}

/// Whether what a player did, `did`, is that the one bound by `b` attacked the controller in their own last turn
/// (CR 508.6).
fn attacked_you(did: &Value, b: i64) -> bool {
    let bound = |v: &Value| kind(v) == Some("Bound") && args(v).int() == Some(b);
    let whom = at(did, "event").get("AttackedPlayer");
    did.obj().is_some_and(|p| p.len() == 3)
        && at(did, "event").obj().is_some_and(|p| p.len() == 1)
        && whom.is_some_and(|p| kind(p) == Some("AbilityController"))
        && bound(at(did, "player"))
        && at(did, "window").get("LastTurnOf").is_some_and(bound)
}

/// Whether the history `h` is "attacked this turn" of the player bound by `b` (CR 508.1).
fn attacked(h: &Value, b: i64) -> bool {
    let p = at(at(h, "event"), "Player");
    let of = at(p, "players");
    at(h, "measure").str() == Some("Occurrences")
        && at(h, "window").str() == Some("ThisTurn")
        && at(p, "event").str() == Some("Attacks")
        && at(p, "objects").is_null()
        && kind(of) == Some("One")
        && kind(args(of)) == Some("Bound")
        && args(args(of)).int() == Some(b)
}

/// The player a comparison is with, and `cond` with the controller in that player's place.
fn against(cond: &Value) -> Result<(PlayerRef, Value), Refusal> {
    let named = |k: &str| super::holds_word(cond, k);
    match (named("EventSubject"), named("AbilityController")) {
        (false, true) => Ok((PlayerRef::You, cond.clone())),
        (true, false) => Ok((PlayerRef::EventSubject, renamed(cond))),
        _ => Err(shape("player target")),
    }
}

/// `v` with the attacking player as the one bound by 0.
pub(in crate::lower) fn with_attacker_bound(v: &Value) -> Value {
    if kind(v) == Some("AttackingPlayer") {
        return Value::Obj(vec![
            ("args".to_owned(), Value::Int(0)),
            ("kind".to_owned(), Value::Str("Bound".into())),
        ]);
    }
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(with_attacker_bound).collect()),
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), with_attacker_bound(x)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `v` with the controller in place of the event's player.
fn renamed(v: &Value) -> Value {
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(renamed).collect()),
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| match x.str() {
                    Some("EventSubject") if k == "kind" => {
                        (k.clone(), Value::Str("AbilityController".into()))
                    }
                    _ => (k.clone(), renamed(x)),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}
