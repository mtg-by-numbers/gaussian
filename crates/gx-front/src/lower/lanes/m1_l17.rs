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

use super::super::filter::{comparison, number, player_ref, relation_of, set};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::{Ability, ActCond, Limits, Step};
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Counter;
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
    ability: Some(ability),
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
            Some(r @ Relation::You) if *zone == Zone::Battlefield => {
                all.insert(1, Filter::Controller(r))
            }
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
    measure_of(yours)
}

/// The measure `yours` is of the controller: its life total or a count of the
/// objects it controls or owns.
pub(in crate::lower) fn measure_of(yours: Num) -> Result<Measure, Refusal> {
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
    // CR 122.1f, 102.2: "an opponent has N or more poison counters" (corrupted)
    // or "an opponent is poisoned".
    if kind(cond) == Some("Compare") && kind(field(args(cond), "left")) == Some("CountCounters") {
        return opponent_counters(bound, cond);
    }
    if bound_poisoned(bound, cond) {
        return Ok(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Num::Fixed(1)));
    }
    if let Some(c) = opponent_count(bound, cond)? {
        return Ok(c);
    }
    measure(bound, cond).map(Cond::OpponentHasMore)
}

fn bound_poisoned(bound: &Value, cond: &Value) -> bool {
    let p = field(args(cond), "player");
    bound.int().is_some_and(|b| kind(cond) == Some("PlayerState") && field(args(cond), "state").str() == Some("Poisoned") && kind(p) == Some("Bound") && args(p).int() == Some(b))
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
        (Zone::Hand | Zone::Graveyard | Zone::Battlefield, Some(_)) => {}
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
    if bound_poisoned(field(a, "binding"), cond) {
        return Some(Ok(Cond::OpponentCounters(Counter::Poison, Cmp::Ge, Num::Fixed(1))));
    }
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

/// Exempts the parser kinds of supported `PlayerState` tests inside an ability
/// that holds them, and `PlayerSet::Matching`/`Intersection` when
/// [`rewrite_body_counts`] rewrites the ability.
fn exempt(a: &Value, k: &str) -> bool {
    const STATES: [(&str, bool); 9] = [
        ("Monarch", true),
        ("Poisoned", false),
        ("InTheirMainPhase", false),
        ("MaxSpeed", false),
        ("CitysBlessing", false),
        ("CommittedCrime", false),
        ("Descended", false),
        ("CompletedDungeon", false),
        ("FullParty", false),
    ];
    if super::dungeon::exempt_completed(a, k) {
        return true;
    }
    if k == "Condition::PlayerState" {
        return STATES.iter().any(|&(s, you)| has_state_test(a, s, you));
    }
    if let Some(s) = k.strip_prefix("PlayerState::") {
        return STATES.iter().any(|&(name, you)| name == s && has_state_test(a, name, you));
    }
    matches!(k, "PlayerSet::Matching" | "PlayerSet::Intersection")
        && rewrite_body_counts(a).is_some()
}

/// Whether `v` holds a `PlayerState` node for `state` whose player satisfies
/// the exemption rule (controller-only when `you_only`, else any `player_ref`).
fn has_state_test(v: &Value, state: &str, you_only: bool) -> bool {
    if raw_kind(v) == Some("PlayerState")
        && let Some(a) = raw(v, "args")
        && raw(a, "state").and_then(Value::str) == Some(state)
        && let Some(p) = raw(a, "player")
        && if you_only {
            raw_kind(p) == Some("AbilityController")
        } else {
            player_ref_ok_raw(p)
        }
    {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(|x| has_state_test(x, state, you_only)),
        Value::Obj(m) => m.iter().any(|(_, x)| has_state_test(x, state, you_only)),
        _ => false,
    }
}

/// Checks whether `p` is accepted by `player_ref` without crediting reads.
fn player_ref_ok_raw(p: &Value) -> bool {
    match raw_kind(p) {
        Some("AbilityController" | "EventSubject" | "Opponent") => true,
        Some("Target") => raw(p, "args").is_some_and(|a| raw(a, "slot").is_some()),
        Some("Bound") => raw(p, "args").and_then(Value::int).is_some(),
        Some("ControllerOf" | "OwnerOf" | "DefendingPlayerOf") => raw(p, "args").is_some(),
        _ => false,
    }
}

/// A condition `c` of kind `PlayerState` (CR 726.2, 702.131c, 702.179e,
/// 700.13, 700.11, 309.7, 700.8c, 122.1f, 505.1); any other state or
/// non-controller `Monarch` refuses by shape.
pub fn player_state(c: &Value) -> Option<Result<Cond, Refusal>> {
    (kind(c) == Some("PlayerState")).then(|| {
        let a = args(c);
        let p = player_ref(field(a, "player")).map_err(|_| shape("player state"))?;
        let hist = |h| {
            Cond::Compare(
                Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::One(p), h))),
                Cmp::Ge,
                Num::Fixed(1),
            )
        };
        match (p, field(a, "state").str()) {
            (PlayerRef::You, Some("Monarch")) => Ok(Cond::Monarch(PlayerRef::You)),
            (PlayerRef::You, Some("CitysBlessing")) => {
                // CR 702.131c, 702.131d: the designation, not a count of permanents.
                Ok(if crate::toggle::on("blessing-read-as-monarch") {
                    Cond::Monarch(PlayerRef::You)
                } else {
                    Cond::CitysBlessing(PlayerRef::You)
                })
            }
            (p, Some("CitysBlessing")) => Ok(Cond::CitysBlessing(p)),
            (p, Some("MaxSpeed")) => Ok(Cond::MaxSpeed(p)),
            (_, Some("CommittedCrime")) => Ok(hist(History::Crimes)),
            (_, Some("Descended")) => Ok(hist(History::Descended)),
            (PlayerRef::You, Some("CompletedDungeon")) => Ok(super::dungeon::completed_cond()),
            (p, Some("CompletedDungeon")) => Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::DungeonsCompleted(p))),
                Cmp::Ge,
                Num::Fixed(1),
            )),
            (p, Some("FullParty")) => Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::PartySize(p))),
                Cmp::Ge,
                Num::Fixed(4),
            )),
            // CR 122.1f: a player is poisoned iff they have one or more poison counters.
            (p, Some("Poisoned")) => Ok(Cond::Compare(
                Num::Expr(Box::new(Expr::PlayerCounters(
                    Counter::Poison,
                    PlayerSet::One(p),
                ))),
                Cmp::Ge,
                Num::Fixed(1),
            )),
            // CR 505.1: it is that player's turn and a main phase.
            (p, Some("InTheirMainPhase")) => Ok(Cond::All(vec![
                Cond::ActivePlayerIs(p),
                Cond::Any(vec![
                    Cond::DuringStep(Step::PrecombatMain),
                    Cond::DuringStep(Step::PostcombatMain),
                ]),
            ])),
            _ => Err(shape("player state")),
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
    let (b, cond) = (field(a, "binding"), field(a, "condition"));
    Some(match measure(b, cond) {
        Ok(m) => Ok(Num::Expr(Box::new(Expr::OpponentsWithMore(m)))),
        Err(_) => measure_by(b, cond, Cmp::Lt)
            .map(|m| Num::Expr(Box::new(Expr::OpponentsWithFewer(m))))
            .or_else(|_| measure(b, cond).map(|m| Num::Expr(Box::new(Expr::OpponentsWithMore(m))))),
    })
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

/// `a` names the controller and "has committed a crime this turn" (CR 700.13).
pub(crate) fn is_committed_crime_you(a: &Value) -> bool {
    field(a, "state").str() == Some("CommittedCrime")
        && kind(field(a, "player")) == Some("AbilityController")
}

fn raw<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, x)| x),
        _ => None,
    }
}

fn raw_kind(v: &Value) -> Option<&str> {
    raw(v, "kind")?.str()
}

fn raw_has_kind(v: &Value, want: &str) -> bool {
    raw_kind(v) == Some(want)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| raw_has_kind(x, want)),
            Value::Arr(xs) => xs.iter().any(|x| raw_has_kind(x, want)),
            _ => false,
        }
}

fn mk_obj(members: &[(&str, Value)]) -> Value {
    Value::Obj(members.iter().map(|(k, v)| ((*k).into(), v.clone())).collect())
}

fn mk_node(k: &str, a: Value) -> Value {
    mk_obj(&[("kind", Value::Str(k.into())), ("args", a)])
}

fn set_field(v: &Value, key: &str, val: Value) -> Option<Value> {
    let Value::Obj(m) = v else { return None };
    let out = m.iter().map(|(k, x)| (k.clone(), if k == key { val.clone() } else { x.clone() }));
    Some(Value::Obj(out.collect()))
}

fn map_json(v: &Value, f: &mut impl FnMut(&Value) -> Option<Value>) -> Value {
    if let Some(r) = f(v) {
        return r;
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), map_json(x, f))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| map_json(x, f)).collect()),
        _ => v.clone(),
    }
}

fn bind_val(id: i64, val: Value) -> Value {
    mk_node("Effect", mk_obj(&[("result", Value::Int(id)), ("operation", mk_node("BindValue", mk_obj(&[("value", val)])))]))
}

fn if_stmt(cond: Value, then: Vec<Value>, otherwise: Vec<Value>) -> Value {
    mk_node("If", mk_obj(&[("condition", cond), ("then", mk_obj(&[("instructions", Value::Arr(then))])), ("otherwise", mk_obj(&[("instructions", Value::Arr(otherwise))]))]))
}

fn ability(a: &Value) -> Answer<Ability> {
    let copy = rewrite_body_counts(a)?;
    let since = crate::fields::mark();
    let res = crate::lower::ability::ability(&copy);
    if res.is_ok() {
        crate::fields::read_rewritten(since, a, &copy);
        credit_body_counts(since, a, &copy);
    }
    Some(res)
}

fn unwrap_pres(mut v: &Value) -> &Value {
    while raw_kind(v) == Some("WithPresentation") {
        let Some(next) = raw(v, "args").and_then(|a| raw(a, "ability")) else { break };
        v = next;
    }
    v
}

/// Credits rewritten `CountPlayers` instructions against their expanded
/// `BindValue` + `ForEachPlayer` + rebuilt instruction sequence (#3536),
/// using `raw` inspection and leaf-only `consume` on the rewritten `scope`.
fn credit_body_counts(since: crate::fields::Mark, orig: &Value, copy: &Value) {
    let ins = |x| {
        raw(x, "args")
            .and_then(|a| raw(a, "body"))
            .and_then(|b| raw(b, "instructions"))
            .and_then(Value::arr)
            .unwrap_or(&[])
    };
    let (o_ins, c_ins, mut ci) = (ins(unwrap_pres(orig)), ins(unwrap_pres(copy)), 0usize);
    for oi in o_ins {
        let Some(cn) = c_ins.get(ci) else { break };
        let is_bind = |v: &Value| {
            raw_kind(v) == Some("Effect")
                && raw(v, "args").and_then(|a| raw(a, "operation")).and_then(raw_kind)
                    == Some("BindValue")
        };
        if raw_has_kind(oi, "CountPlayers") && is_bind(cn) {
            let mut loops = Vec::new();
            while ci + 1 < c_ins.len() && is_bind(&c_ins[ci]) && raw_kind(&c_ins[ci + 1]) == Some("ForEachPlayer") {
                loops.push(&c_ins[ci + 1]);
                ci += 2;
            }
            if let Some(rebuilt) = c_ins.get(ci) {
                crate::fields::read_rewritten(since, oi, rebuilt);
                let mut cps = Vec::new();
                collect_count_players(oi, &mut cps);
                for (cp, fe) in cps.into_iter().zip(loops) {
                    credit_one_count(since, cp, fe);
                }
            }
        } else {
            crate::fields::read_rewritten(since, oi, cn);
        }
        ci += 1;
    }
}

fn collect_count_players<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if count_matching_raw(v).is_some() {
        out.push(v);
        return;
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| collect_count_players(x, out)),
        Value::Arr(xs) => xs.iter().for_each(|x| collect_count_players(x, out)),
        _ => {}
    }
}

fn credit_one_count(since: crate::fields::Mark, orig_cp: &Value, copy_fe: &Value) {
    let Some(ps) = raw(orig_cp, "args") else { return };
    let (opp_opt, m_node) = match (raw_kind(ps), raw(ps, "args").and_then(Value::arr)) {
        (Some("Matching"), _) => (None, Some(ps)),
        (Some("Intersection"), Some([o, mm])) if raw_kind(mm) == Some("Matching") => (Some(o), Some(mm)),
        _ => (None, None),
    };
    let Some(ma) = m_node.and_then(|m| raw(m, "args")) else { return };
    let Some(orig_cond) = raw(ma, "condition") else { return };
    let Some(fea) = raw(copy_fe, "args") else { return };
    if let (Some(ob), Some(cb)) = (raw(ma, "binding"), raw(fea, "binding")) {
        crate::fields::read_rewritten(since, ob, cb);
        crate::fields::read(ob);
    }
    if let (Some(oo), Some(cp)) = (opp_opt, raw(fea, "players")) {
        crate::fields::read_rewritten(since, oo, cp);
        crate::fields::read(oo);
    }
    let copy_if = raw(fea, "body")
        .and_then(|b| raw(b, "instructions"))
        .and_then(Value::arr)
        .and_then(|xs| xs.first())
        .and_then(|i| raw(i, "args"));
    if let Some(if_args) = copy_if {
        crate::fields::read_rewritten(since, ma, if_args);
        if let Some(cc) = raw(if_args, "condition") {
            credit_cond(since, orig_cond, cc);
        }
    }
    crate::fields::read(ps);
    if opp_opt.is_some()
        && let Some(inter_args) = raw(ps, "args")
    {
        crate::fields::read(inter_args);
    }
    if let Some(m) = m_node {
        crate::fields::read(m);
        if let Some(ma) = raw(m, "args") {
            crate::fields::read(ma);
        }
    }
}

/// Aligns `orig_cond` with `copy_cond` (where `zone_players_to_ctl` may have
/// replaced `Zone(Players(Battlefield))` scopes with `Shared(Battlefield)` +
/// `ControlledBy`) and consumes only the replaced `scope` leaf.
fn credit_cond(since: crate::fields::Mark, orig: &Value, copy: &Value) {
    crate::fields::read_rewritten(since, orig, copy);
    if let (Some((of, os)), Some(cf)) = (bound_bf_scope_raw(orig), shared_bf_filter_raw(copy)) {
        let o_clauses: Vec<&Value> = match raw_kind(of) {
            Some("AllOf") => raw(of, "args").and_then(Value::arr).map(|a| a.iter().collect()).unwrap_or_default(),
            Some("Any") => Vec::new(),
            _ => vec![of],
        };
        let c_clauses: Vec<&Value> = match raw_kind(cf) {
            Some("AllOf") => raw(cf, "args").and_then(Value::arr).map(|a| a.iter().collect()).unwrap_or_default(),
            _ => vec![cf],
        };
        for (oc, cc) in o_clauses.into_iter().zip(c_clauses) {
            crate::fields::read_rewritten(since, oc, cc);
        }
        crate::fields::consume(os, "CR 608.2c: bound battlefield scope rewritten to ControlledBy");
        if let Some(ok) = raw(orig, "args").and_then(|a| raw(a, "kind")) {
            crate::fields::read(ok);
        }
        crate::fields::read(of);
        return;
    }
    match (orig, copy) {
        (Value::Obj(m), Value::Obj(_)) => {
            for (k, v) in m {
                if let Some(w) = raw(copy, k) {
                    credit_cond(since, v, w);
                }
            }
        }
        (Value::Arr(os), Value::Arr(cs)) if os.len() == cs.len() => {
            os.iter().zip(cs).for_each(|(v, w)| credit_cond(since, v, w));
        }
        _ => {}
    }
}

fn bound_bf_scope_raw(z: &Value) -> Option<(&Value, &Value)> {
    let za = (raw_kind(z) == Some("Zone")).then(|| raw(z, "args"))??;
    let scope = (raw(za, "kind").and_then(Value::str) == Some("Permanent")).then(|| raw(za, "scope"))??;
    let ps = raw(scope, "Players")?;
    let one = (raw(ps, "zone").and_then(Value::str) == Some("Battlefield")).then(|| raw(ps, "players"))??;
    let ok = raw_kind(one) == Some("One") && raw(one, "args").and_then(raw_kind) == Some("Bound");
    ok.then(|| raw(za, "filter").map(|f| (f, scope)))?
}

fn shared_bf_filter_raw(z: &Value) -> Option<&Value> {
    let za = (raw_kind(z) == Some("Zone")).then(|| raw(z, "args"))??;
    let ok = raw(za, "scope").and_then(|s| raw(s, "Shared")).and_then(Value::str) == Some("Battlefield");
    ok.then(|| raw(za, "filter"))?
}

fn shared_bf(f: &Value, ctl: Value) -> Option<Value> {
    let combined = match raw_kind(f) {
        Some("Any") => ctl,
        Some("AllOf") => { let mut xs = raw(f, "args")?.arr()?.to_vec(); xs.push(ctl); mk_node("AllOf", Value::Arr(xs)) }
        _ => mk_node("AllOf", Value::Arr(vec![f.clone(), ctl])),
    };
    let scope = mk_obj(&[("Shared", Value::Str("Battlefield".into()))]);
    Some(mk_node("Zone", mk_obj(&[("filter", combined), ("kind", Value::Str("Permanent".into())), ("scope", scope)])))
}

fn bound_bf_filter(z: &Value, b: i64) -> Option<(&Value, &Value)> {
    let za = (raw_kind(z) == Some("Zone")).then(|| raw(z, "args"))??;
    let ps = (raw(za, "kind").and_then(Value::str) == Some("Permanent"))
        .then(|| raw(za, "scope").and_then(|s| raw(s, "Players")))??;
    let one = (raw(ps, "zone").and_then(Value::str) == Some("Battlefield")).then(|| raw(ps, "players"))??;
    let ok = raw_kind(one) == Some("One")
        && raw(one, "args").and_then(raw_kind) == Some("Bound")
        && raw(one, "args").and_then(|a| raw(a, "args")).and_then(Value::int) == Some(b);
    ok.then(|| raw(za, "filter").map(|f| (f, one)))?
}

fn zone_players_to_ctl(v: &Value, b: i64) -> Value {
    map_json(v, &mut |x| {
        let (f, one) = bound_bf_filter(x, b)?;
        shared_bf(f, mk_node("ControlledBy", one.clone()))
    })
}

fn skip_cond(c: &Value) -> bool {
    raw_has_kind(c, "PlayerTook") || raw_has_kind(c, "MovedBy") || raw_has_kind(c, "Transition")
}

fn for_each(b: i64, opp: bool, body: Vec<Value>) -> Value {
    let ps = if opp {
        mk_node("OpponentsOf", mk_obj(&[("kind", Value::Str("AbilityController".into()))]))
    } else {
        mk_obj(&[("kind", Value::Str("All".into()))])
    };
    mk_node("ForEachPlayer", mk_obj(&[
        ("binding", Value::Int(b)),
        ("players", ps),
        ("starting_with", Value::Null),
        ("in_chosen_direction", Value::Bool(false)),
        ("body", mk_obj(&[("instructions", Value::Arr(body))])),
    ]))
}

fn opponents_raw(v: &Value) -> bool {
    matches!(raw_kind(v), Some("OpponentsOf" | "OthersThan"))
        && raw(v, "args").and_then(raw_kind) == Some("AbilityController")
}

fn count_matching_raw(v: &Value) -> Option<(bool, i64, &Value)> {
    if raw_kind(v) != Some("CountPlayers") {
        return None;
    }
    let ps = raw(v, "args")?;
    let (opp, m) = match (raw_kind(ps), raw(ps, "args").and_then(Value::arr)) {
        (Some("Matching"), _) => (false, raw(ps, "args")?),
        (Some("Intersection"), Some([o, mm])) if opponents_raw(o) && raw_kind(mm) == Some("Matching") => {
            (true, raw(mm, "args")?)
        }
        _ => return None,
    };
    let (b, c) = (raw(m, "binding")?.int()?, raw(m, "condition")?);
    if is_opponents_more_or_fewer_raw(opp, b, c) {
        return None;
    }
    (!skip_cond(c)).then_some((opp, b, c))
}

/// Leaves `CountPlayers` shapes already lowered directly by `opponents_with_more`
/// untouched (no `ForEachPlayer` rewrite).
fn is_opponents_more_or_fewer_raw(opp: bool, b: i64, c: &Value) -> bool {
    if raw_kind(c) != Some("Compare") {
        return false;
    }
    let Some(ca) = raw(c, "args") else { return false };
    let Some(ta) = raw(ca, "test").filter(|t| raw_kind(t) == Some("Compare")).and_then(|t| raw(t, "args")) else {
        return false;
    };
    let cmp = raw(ta, "comparison").and_then(Value::str);
    let side_matches = matches!(
        (opp, cmp),
        (true, Some("Greater" | "Less")) | (false, Some("Less"))
    );
    side_matches && raw(ca, "left").is_some_and(|l| unbound(l, b) != *l)
        && raw(ta, "value").is_some_and(|r| unbound(r, b) == *r)
}

fn rewrite_count_inst(inst: &Value, next_id: &mut i64) -> Option<Vec<Value>> {
    let mut prefix = Vec::new();
    let replaced = map_json(inst, &mut |v| {
        let ((opp, b, c), id) = (count_matching_raw(v)?, *next_id);
        *next_id += 1;
        let inc = bind_val(id, mk_node("Add", Value::Arr(vec![mk_node("BoundValue", Value::Int(id)), mk_node("Constant", Value::Int(1))])));
        prefix.extend([bind_val(id, mk_node("Constant", Value::Int(0))), for_each(b, opp, vec![if_stmt(zone_players_to_ctl(c, b), vec![inc], vec![])])]);
        Some(mk_node("BoundValue", Value::Int(id)))
    });
    (!prefix.is_empty()).then(|| { prefix.push(replaced); prefix })
}

fn rewrite_body_counts(a: &Value) -> Option<Value> {
    if raw_kind(a) == Some("WithPresentation") {
        let inner = rewrite_body_counts(raw(a, "args").and_then(|x| raw(x, "ability"))?)?;
        return Some(mk_node("WithPresentation", set_field(raw(a, "args")?, "ability", inner)?));
    }
    let k = raw_kind(a).filter(|k| matches!(*k, "Spell" | "Activated" | "Triggered"))?;
    let body = raw(a, "args").and_then(|x| raw(x, "body"))?;
    let ins = raw(body, "instructions")?.arr()?;
    if raw_has_kind(body, "BindValue") {
        return None;
    }
    let (mut next_id, mut changed, mut out) = (0i64, false, Vec::with_capacity(ins.len()));
    for inst in ins {
        if raw_kind(inst) == Some("Effect")
            && raw_has_kind(inst, "CountPlayers")
            && let Some(xs) = rewrite_count_inst(inst, &mut next_id)
        {
            changed = true;
            out.extend(xs);
        } else {
            out.push(inst.clone());
        }
    }
    let aa = raw(a, "args")?;
    changed.then(|| mk_node(k, set_field(aa, "body", mk_obj(&[("instructions", Value::Arr(out))])).unwrap()))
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
