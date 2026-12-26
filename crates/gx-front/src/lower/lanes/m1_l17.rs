//! `gx-front::lower::lanes::m1_l17`: the M1L-17 lane's lowering, the
//! conditions the M1 cards test (CR 603.4, 602.5b, 903.7):
//!
//! - An opponent having more life than you, or controlling
//!   more creatures than you: an `ExistsPlayer` over the controller's
//!   opponents whose condition compares a bound player's measure with the
//!   controller's, `Greater`, lowers to [`Cond::OpponentHasMore`]. The
//!   release writes the bound side as the same expression as the
//!   controller's with the loop's player in place of the controller, so the
//!   two sides must lower to one number once the bound player is read as the
//!   controller (a life total, or the count of a set).
//! - A count of the opponents with more cards in hand than you: the
//!   `CountPlayers` of the opponents intersected with the same match lowers to
//!   [`Expr::OpponentsWithMore`]; a count of the players with fewer
//!   creatures than you (a `Matching` of all players, `Less`) lowers to
//!   [`Expr::OpponentsWithFewer`].
//! - Controlling the artifact of the highest mana value (a tie counts): a
//!   controls reading (`flow::controls`) of at least one `Extreme` of a set lowers to
//!   [`Cond::HighestAmong`] (the highest only, never the lowest).
//! - An activation limit of a life total at least N above its starting
//!   value: the activation condition lowers to
//!   [`ActCond::LifeAtLeastAboveStart`] through the `limits` hook.
//!
//! - "if you're the monarch": a `PlayerState` of `Monarch` for the controller
//!   lowers to [`Cond::Monarch`], read inside a routine branch by a `GET` of
//!   `prop::MONARCH` (CR 726.2, 726.3, 608.2c). Another player, or the
//!   controller of the source's host (`m1_z4`'s static condition), is not
//!   this shape.

use super::super::filter::{comparison, number, relation_of, set};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::{ActCond, Limits};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Condition::ExistsPlayer",
    "PlayerSet::Matching",
    "ObjectFilter::Extreme",
    "Expr::StartingLife",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    limits: Some(limits),
    number: Some(opponents_with_more),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` with every player bound by loop `b` read as the ability's controller.
fn unbound(v: &Value, b: i64) -> Value {
    if kind(v) == Some("Bound") && args(v).int() == Some(b) {
        return Value::Obj(vec![(
            "kind".to_owned(),
            Value::Str("AbilityController".to_owned()),
        )]);
    }
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| unbound(x, b)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), unbound(x, b))).collect()),
        other => other.clone(),
    }
}

/// The filter a counted set `s` is tested by for one seat: its zone, what it
/// holds, and for a hand or other hidden zone "owned by that seat" (the
/// engine reads each seat as the filter's "you", CR 603.4).
fn counted(s: &ObjSet) -> Result<Filter, Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return Err(shape("measure set"));
    };
    let mut all = vec![Filter::Zone(*zone), filter.clone()];
    if let Some(p) = players {
        match relation_of(*p) {
            Some(r @ Relation::You) => all.push(Filter::Owner(r)),
            _ => return Err(shape("measure players")),
        }
    }
    Ok(Filter::AllOf(all))
}

/// What a player has more of: a `Compare` of `Greater` whose left side is the
/// bound player `binding`'s measure and whose right side is the controller's
/// (CR 603.4).
fn measure(binding: &Value, cond: &Value) -> Result<Measure, Refusal> {
    measure_by(binding, cond, Cmp::Gt)
}

/// [`measure`] for the comparison `want`: `Gt` is "has more", `Lt` "has
/// fewer" (the bound player's side compared with the controller's).
fn measure_by(binding: &Value, cond: &Value, want: Cmp) -> Result<Measure, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let t = field(a, "test");
    if kind(cond) != Some("Compare") || kind(t) != Some("Compare") {
        return Err(shape("exists player condition"));
    }
    let ta = args(t);
    if comparison(field(ta, "comparison"))? != want {
        return Err(shape("exists player comparison"));
    }
    let (left, right) = (field(a, "left"), field(ta, "value"));
    let theirs = unbound(left, b);
    if theirs == *left {
        return Err(shape("exists player binding unused"));
    }
    let yours = number(right)?;
    let since = crate::fields::mark();
    if yours != number(&theirs)? {
        return Err(shape("exists player sides differ"));
    }
    // #3536: the bound side lowered as its copy with the controller in place.
    crate::fields::read_rewritten(since, left, &theirs);
    match yours {
        Num::Expr(e) if *e == Expr::Life(PlayerRef::You) => Ok(Measure::Life),
        Num::Count(s) => counted(&s).map(Measure::Count),
        _ => Err(shape("exists player measure")),
    }
}

/// `a` is the controller's opponents.
fn opponents(p: &Value) -> bool {
    kind(p) == Some("OpponentsOf") && kind(args(p)) == Some("AbilityController")
}

/// `p` is every player other than the controller (CR 102.3).
fn others(p: &Value) -> bool {
    kind(p) == Some("OthersThan") && kind(args(p)) == Some("AbilityController")
}

/// `p` is the controller alone.
fn you(p: &Value) -> bool {
    kind(p) == Some("One") && kind(args(p)) == Some("AbilityController")
}

/// A condition `c` of kind `ExistsPlayer`, or `None` for another kind
/// (`lower::flow::condition`'s last arm).
///
/// The sets (CR 102.1, 102.3): the opponents, or every other player (all of
/// them opponents in free-for-all), is the opponents' form; the controller
/// alone is the test with the bound player read as the controller; every
/// player is `Any` of the two, tested as it resolves too (CR 603.4).
pub fn condition(c: &Value) -> Option<Result<Cond, Refusal>> {
    (kind(c) == Some("ExistsPlayer")).then(|| {
        let a = args(c);
        let (bound, cond, players) = (field(a, "binding"), field(a, "condition"), field(a, "players"));
        let b = bound.int().ok_or_else(|| shape("exists player binding"))?;
        if you(players) {
            return super::super::flow::condition(&unbound(cond, b));
        }
        // CR 603.4, 601.2i: some player cast two or more spells in the turn before.
        if kind(players) == Some("All") && super::last_turn_casts::is_exists_form(cond) {
            return super::last_turn_casts::some_cast(b, cond);
        }
        if kind(players) == Some("All") {
            return every_player(bound, cond, b);
        }
        if !opponents(players) && !others(players) {
            return Err(shape("exists player players"));
        }
        opponent_form(bound, cond)
    })
}

/// "A player ..." over every player: the lowest life total, or the test of
/// the controller alone and of some opponent. Only a form that has both
/// halves lowers; any other measure refuses by its shape.
fn every_player(bound: &Value, cond: &Value, b: i64) -> Result<Cond, Refusal> {
    // CR 119.1, 800.4a: "a player has N or less life".
    if kind(cond) == Some("Compare") && bound_life(field(args(cond), "left"), b) {
        let t = field(args(cond), "test");
        let (op, n) = (comparison(field(args(t), "comparison"))?, number(field(args(t), "value"))?);
        return match (op, n) {
            (Cmp::Le, n @ Num::Fixed(_)) => {
                Ok(Cond::Compare(Num::Expr(Box::new(Expr::LowestLife)), Cmp::Le, n))
            }
            _ => Err(shape("exists player life")),
        };
    }
    let theirs = opponent_form(bound, cond)?;
    if !matches!(theirs, Cond::OpponentHistory(..) | Cond::OpponentCount(..)) {
        return Err(shape("exists player players"));
    }
    let yours = super::super::flow::condition(&unbound(cond, b))?;
    Ok(Cond::Any(vec![yours, theirs]))
}

/// `v` is the life total of the bound player `b`.
fn bound_life(v: &Value, b: i64) -> bool {
    kind(v) == Some("PlayerNumber")
        && field(args(v), "number").str() == Some("Life")
        && kind(field(args(v), "player")) == Some("Bound")
        && args(field(args(v), "player")).int() == Some(b)
}

/// The condition of an `ExistsPlayer` over the controller's opponents.
fn opponent_form(bound: &Value, cond: &Value) -> Result<Cond, Refusal> {
    // M1P-5c: the compared side is an event history, not a measure.
    if kind(field(args(cond), "left")) == Some("EventHistory") {
        return super::m1p_history::opponent_history(bound, cond);
    }
    // M1P-5c: "during an opponent's turn".
    if kind(cond) == Some("PlayerIsActive") {
        return super::m1p_history::opponent_active(bound, cond);
    }
    // CR 122.1f, 102.2: "an opponent has N or more poison counters" (corrupted).
    if kind(cond) == Some("Compare") && kind(field(args(cond), "left")) == Some("CountCounters") {
        return opponent_counters(bound, cond);
    }
    if let Some(c) = opponent_count(bound, cond)? {
        return Ok(c);
    }
    measure(bound, cond).map(Cond::OpponentHasMore)
}

/// A count of a bound player's objects compared with a constant that does not
/// mention that player (CR 402.3, 404.1, 109.1, 102.2, 508.3a). `None` when
/// the other side is not a constant.
///
/// A hand is a hidden zone: its size is public, what it holds is not, so a
/// filter on the cards of a hand refuses (CR 402.3). Any other zone (a library,
/// exile) refuses by its shape.
pub(crate) fn bound_player_count(
    bound: &Value,
    cond: &Value,
) -> Result<Option<(Filter, Cmp, Num)>, Refusal> {
    let b = bound.int().ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let t = field(a, "test");
    let (left, right) = (field(a, "left"), field(args(t), "value"));
    if kind(cond) != Some("Compare") || kind(t) != Some("Compare") {
        return Ok(None);
    }
    let n = match number(right) {
        Ok(n @ Num::Fixed(_)) if unbound(right, b) == *right => n,
        _ => return Ok(None),
    };
    if unbound(left, b) == *left {
        return Err(shape("exists player binding unused"));
    }
    let op = comparison(field(args(t), "comparison"))?;
    let copy = unbound(left, b);
    let since = crate::fields::mark();
    let Num::Count(set) = number(&copy)? else {
        return Err(shape("exists player measure"));
    };
    // The bound player read as "you": a member the count read in the copy is read.
    crate::fields::read_rewritten(since, left, &copy);
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = &*set
    else {
        return Err(shape("measure set"));
    };
    match (zone, players) {
        (Zone::Hand, Some(_)) if !matches!(filter, Filter::Any | Filter::Card) => {
            return Err(shape("exists player hand filter"));
        }
        (Zone::Hand | Zone::Graveyard, Some(_)) => {}
        (Zone::Battlefield, None) if controlled(filter) => {}
        _ => return Err(shape("exists player zone")),
    }
    Ok(Some((counted(&set)?, op, n)))
}

/// "An opponent has N or more cards in their hand (or graveyard)" and "an
/// opponent controls N or more permanents" (CR 402.3, 404.1, 109.1, 102.2).
fn opponent_count(bound: &Value, cond: &Value) -> Result<Option<Cond>, Refusal> {
    Ok(bound_player_count(bound, cond)?.map(|(f, op, n)| Cond::OpponentCount(f, op, n)))
}

/// `f` holds a "you control" test at its top (the bound player's, read as
/// "you").
fn controlled(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(controlled),
        _ => false,
    }
}

/// If `c` is an `ExistsPlayer` over the controller's opponents comparing a
/// bound player's `CountCounters`, lowers it to `Cond::OpponentCounters`
/// (CR 122.1f, 102.2; corrupted).
pub(crate) fn opponent_counters_exists(c: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(c) != Some("ExistsPlayer") {
        return None;
    }
    let a = args(c);
    if !opponents(field(a, "players")) {
        return None;
    }
    let cond = field(a, "condition");
    if kind(cond) != Some("Compare") || kind(field(args(cond), "left")) != Some("CountCounters") {
        return None;
    }
    Some(opponent_counters(field(a, "binding"), cond))
}

/// Compares a bound opponent's seat counter count (`CountCounters` on
/// `Players(One(Bound(b)))`) against a number that does not mention `b`.
fn opponent_counters(binding: &Value, cond: &Value) -> Result<Cond, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let (left, t) = (field(a, "left"), field(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(shape("exists player condition"));
    }
    let la = args(left);
    if la.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return Err(shape("counter information"));
    }
    let rec = field(la, "recipients");
    let one = args(rec);
    if kind(rec) != Some("Players")
        || kind(one) != Some("One")
        || kind(args(one)) != Some("Bound")
        || args(args(one)).int() != Some(b)
    {
        return Err(shape("exists player counter recipient"));
    }
    let k = match field(la, "kind") {
        Value::Null => return Err(shape("player counter kind")),
        k => super::super::counter::kind(k)?,
    };
    if k != gx_ir::effect::Counter::Poison {
        return Err(shape("player counter kind"));
    }
    let ta = args(t);
    let op = comparison(field(ta, "comparison"))?;
    let right = field(ta, "value");
    if unbound(right, b) != *right {
        return Err(shape("exists player condition"));
    }
    Ok(Cond::OpponentCounters(k, op, number(right)?))
}

/// Whether `v` holds a `PlayerState` of `Monarch` for the controller.
fn has_monarch_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_monarch_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_monarch_you(args(v)))
                || m.iter().any(|(_, x)| has_monarch_test(x))
        }
        _ => false,
    }
}

/// `a` names the controller and the monarch designation.
fn is_monarch_you(a: &Value) -> bool {
    field(a, "state").str() == Some("Monarch")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// `a` names the controller and the descended state (CR 700.11).
pub(crate) fn is_descended_you(a: &Value) -> bool {
    field(a, "state").str() == Some("Descended")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// `a` names the controller and max speed (`speed >= 4`, CR 702.178a, 702.179e).
pub(crate) fn is_max_speed_you(a: &Value) -> bool {
    field(a, "state").str() == Some("MaxSpeed")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// `a` names the controller and the city's blessing (CR 702.131c).
pub(crate) fn is_blessed_you(a: &Value) -> bool {
    field(a, "state").str() == Some("CitysBlessing")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// Whether `v` holds a `PlayerState` of `CitysBlessing` for the controller.
fn has_blessing_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_blessing_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_blessed_you(args(v)))
                || m.iter().any(|(_, x)| has_blessing_test(x))
        }
        _ => false,
    }
}

/// `a` names the controller and "has committed a crime this turn" (CR 700.13).
pub(crate) fn is_committed_crime_you(a: &Value) -> bool {
    field(a, "state").str() == Some("CommittedCrime")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// Whether `v` holds a `PlayerState` of `CommittedCrime` for the controller.
fn has_crime_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_crime_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_committed_crime_you(args(v)))
                || m.iter().any(|(_, x)| has_crime_test(x))
        }
        _ => false,
    }
}

/// Whether `v` holds a `PlayerState` of `MaxSpeed` for the controller.
fn has_max_speed_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_max_speed_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_max_speed_you(args(v)))
                || m.iter().any(|(_, x)| has_max_speed_test(x))
        }
        _ => false,
    }
}

/// Whether `v` holds a `PlayerState` of `Descended` for the controller.
fn has_descended_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_descended_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_descended_you(args(v)))
                || m.iter().any(|(_, x)| has_descended_test(x))
        }
        _ => false,
    }
}

/// `a` names the controller and a full party (CR 700.8c).
fn is_full_party_you(a: &Value) -> bool {
    field(a, "state").str() == Some("FullParty")
        && kind(field(a, "player")) == Some("AbilityController")
}

/// Whether `v` holds a `PlayerState` of `FullParty` for the controller.
fn has_full_party_test(v: &Value) -> bool {
    match v {
        Value::Arr(a) => a.iter().any(has_full_party_test),
        Value::Obj(m) => {
            (kind(v) == Some("PlayerState") && is_full_party_you(args(v)))
                || m.iter().any(|(_, x)| has_full_party_test(x))
        }
        _ => false,
    }
}

/// Exempts the parser kinds of the monarch, max-speed, full-party or descended
/// test inside an ability that holds it for the controller (CR 726.2, 702.179e,
/// 700.8c, 700.11).
fn exempt(a: &Value, k: &str) -> bool {
    super::dungeon::exempt_completed(a, k) ||
    (matches!(k, "Condition::PlayerState" | "PlayerState::FullParty") && has_full_party_test(a))
        ||
    (matches!(k, "Condition::PlayerState" | "PlayerState::Monarch") && has_monarch_test(a))
        || (matches!(k, "Condition::PlayerState" | "PlayerState::MaxSpeed")
            && has_max_speed_test(a))
        || (matches!(k, "Condition::PlayerState" | "PlayerState::CitysBlessing")
            && has_blessing_test(a))
        || (matches!(k, "Condition::PlayerState" | "PlayerState::CommittedCrime")
            && has_crime_test(a))
        || (matches!(k, "Condition::PlayerState" | "PlayerState::Descended")
            && has_descended_test(a))
}

/// A condition `c` of kind `PlayerState`: "you're the monarch" lowers to
/// [`Cond::Monarch`] and max speed lowers to [`Cond::MaxSpeed`] of the
/// controller (CR 726.2, 702.179e); any other state or player refuses by shape.
pub fn player_state(c: &Value) -> Option<Result<Cond, Refusal>> {
    (kind(c) == Some("PlayerState")).then(|| {
        let a = args(c);
        if is_monarch_you(a) {
            Ok(Cond::Monarch(PlayerRef::You))
        } else if is_blessed_you(a) {
            // CR 702.131c, 702.131d: the designation, not a count of permanents.
            Ok(if crate::toggle::on("blessing-read-as-monarch") {
                Cond::Monarch(PlayerRef::You)
            } else {
                Cond::CitysBlessing(PlayerRef::You)
            })
        } else if is_max_speed_you(a) {
            Ok(Cond::MaxSpeed(PlayerRef::You))
        } else if is_committed_crime_you(a) {
            // CR 700.13, 500.4: a crime this turn is a tally of at least one.
            Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::TurnHistory(
                    PlayerSet::One(PlayerRef::You),
                    History::Crimes,
                ))),
                Cmp::Ge,
                Num::Fixed(1),
            ))
        } else if is_descended_you(a) {
            // CR 700.11: a permanent card went to the controller's graveyard.
            Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::TurnHistory(
                    PlayerSet::One(PlayerRef::You),
                    History::Descended,
                ))),
                Cmp::Ge,
                Num::Fixed(1),
            ))
        } else if super::dungeon::is_completed_you(a) {
            // CR 309.7: at least one dungeon completed.
            Ok(super::dungeon::completed_cond())
        } else if is_full_party_you(a) {
            // CR 700.8c: a full party is four.
            Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::PartySize(PlayerRef::You))),
                Cmp::Ge,
                Num::Fixed(4),
            ))
        } else {
            Err(shape("player state"))
        }
    })
}

/// A "controls" `a` of an `Extreme` filter (CR 603.4, 202.3), or `None` for
/// any other filter (`lower::flow::condition`'s controls reading).
pub(crate) fn controls_extreme(
    a: &crate::lower::flow::Controls<'_>,
) -> Option<Result<Cond, Refusal>> {
    let f = a.filter;
    (kind(f) == Some("Extreme")).then(|| {
        let x = args(f);
        let one = a.minimum == 1;
        if !one || kind(a.player) != Some("AbilityController") {
            return Err(shape("controls extreme"));
        }
        if !matches!(field(x, "highest"), Value::Bool(true)) {
            return Err(shape("extreme lowest"));
        }
        let p = match field(x, "property").str() {
            Some("Power") => Prop::Power,
            Some("Toughness") => Prop::Toughness,
            Some("ManaValue") => Prop::ManaValue,
            _ => return Err(shape("extreme property")),
        };
        let among = set(field(x, "among"))?;
        counted(&among).map(|f| Cond::HighestAmong(p, f))
    })
}

/// A `CountPlayers` of the controller's opponents intersected with a
/// `Matching` of "has more than you" (CR 603.4), else `None`.
fn opponents_with_more(v: &Value) -> Answer<Num> {
    let ps = args(v);
    if kind(v) != Some("CountPlayers") {
        return None;
    }
    // "for each player who controls fewer ... than you": every player
    // matching `Less` is an opponent, the controller never has fewer than
    // the controller (CR 603.4).
    if kind(ps) == Some("Matching") {
        let a = args(ps);
        return Some(
            measure_by(field(a, "binding"), field(a, "condition"), Cmp::Lt)
                .map(|m| Num::Expr(Box::new(Expr::OpponentsWithFewer(m)))),
        );
    }
    let (true, Some([o, m])) = (kind(ps) == Some("Intersection"), args(ps).arr()) else {
        return None;
    };
    if !opponents(o) || kind(m) != Some("Matching") {
        return None;
    }
    let a = args(m);
    Some(
        measure(field(a, "binding"), field(a, "condition"))
            .map(|m| Num::Expr(Box::new(Expr::OpponentsWithMore(m)))),
    )
}

/// An activated ability's limits when the condition is "your life total is at
/// least N greater than your starting life total" (CR 602.5b, 903.7); every
/// other limits node is the next lane's.
fn limits(l: &Value) -> Answer<Limits> {
    let c = field(l, "condition");
    let a = args(c);
    let t = args(field(a, "test"));
    let sum = field(t, "value");
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let life = kind(field(a, "left")) == Some("PlayerNumber")
        && field(args(field(a, "left")), "number").str() == Some("Life")
        && you(field(args(field(a, "left")), "player"));
    let [start, n] = args(sum).arr()? else {
        return None;
    };
    if !(life
        && kind(c) == Some("Compare")
        && kind(sum) == Some("Add")
        && kind(start) == Some("StartingLife")
        && you(args(start))
        && field(t, "comparison").str() == Some("GreaterOrEqual"))
    {
        return None;
    }
    let n = (kind(n) == Some("Constant"))
        .then(|| args(n).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok());
    let once = crate::lower::activators::once(l).ok()?;
    let plain = null(l.get("activators")) && null(l.get("keyword")) && empty(l.get("modifiers"));
    Some(match n {
        Some(n) if n >= 1 && plain => Ok(Limits {
            sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
            once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
            cond: Some(ActCond::LifeAtLeastAboveStart(n)),
            once,
            ..Limits::default()
        }),
        _ => Err(shape("activation limits")),
    })
}
