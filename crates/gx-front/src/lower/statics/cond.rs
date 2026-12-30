//! `gx-front::lower::statics::cond`: the conditions of a `Conditional` static
//! (CR 611.3a). `flow::condition` reads the card, and [`read`] says which gate of the layer walk
//! holds what it read; only what a static alone can ask (its host's controller, its own
//! restrictions lifted) is read here.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{cond_keys, gate, keys_are, negate, object, tree};
use crate::fields::{self, attempt};
use crate::json::Value;
use crate::lower::players::who::measure_of;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, SeatDesignation};
use gx_ir::flow::{Cond, Measure};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value as Num};

/// The one condition `c` lowers to, or its `Condition::` kind refusal; a kind
/// this module reads but in a shape it does not keeps that kind's refusal, or
/// the shape the shape rules name.
pub(super) fn cond(c: &Value, s: &StaticAbility) -> Result<StaticCond, Refusal> {
    let refuse = || format!("Condition::{}", kind(c).unwrap_or("?"));
    let a = args(c);
    match kind(c) {
        // A condition on an object: the source's own state, or the object it
        // is attached to (`object`).
        Some("ObjectMatches") => object::matches(a)?.ok_or_else(refuse),
        // "During your turn" (CR 102.1, 500.1, 611.3a): the static's controller
        // is the active player. Another player's turn is no lowering here.
        Some("PlayerIsActive") if kind(a) == Some("AbilityController") => {
            Ok(StaticCond::DuringYourTurn)
        }
        // CR 500.1, 500.7, 506.1, 506.8: combat or another named turn window.
        Some("Window") => window(c, a).ok_or_else(refuse),
        // CR 726, 303.4: the controller of the source's host is the monarch.
        Some("PlayerState") if host_monarch(a) => Ok(StaticCond::HostControllerIsMonarch),
        Some("ExistsPlayer") => {
            // CR 611.3a, 109.4: an opponent (any player) controls a matching object; CR 102.1,
            // 500.1: "during turns other than yours".
            if let Some(g) = gate::exists_controls(c).or_else(|| gate::other_turn(c)) {
                return Ok(g);
            }
            attempt(|| read(c).ok())
                .or_else(|| attempt(|| tree::some_player(c, s)))
                .ok_or_else(refuse)
        }
        // The `Not` around "you control another creature with power N or greater" is the
        // "unless" lift of the static's own attack and block restrictions (CR 508.1c, 509.1b).
        Some("Not") => {
            if let Some(n) = other_power(a) {
                unless(s)?;
                return Ok(StaticCond::NoOtherPower(n));
            }
            attempt(|| negation(a, s)).ok_or_else(refuse)
        }
        // CR 611.3a, 608.2c: more than one condition (or a window with whose turn it is).
        Some("AllOf") => all_of(c, s),
        Some("AnyOf") => tree::list(c, s),
        Some("Compare") => {
            cond_keys(a, &["left", "test"])?;
            if let Some(doors) = gate::doors(c) {
                return doors;
            }
            if let Some(k) = over_start(c) {
                return Ok(StaticCond::LifeOverStart(k));
            }
            if at_most_half_start(a) {
                return Ok(StaticCond::LifeAtMostHalfStart);
            }
            attempt(|| tree::players_who(c, s)).map_or_else(|| defender_or_read(c), Ok)
        }
        _ => defender_or_read(c),
    }
}

/// A `Window` static condition: combat (CR 506.1) or another named turn window (CR 500.1, 500.7).
fn window(c: &Value, a: &Value) -> Option<StaticCond> {
    if a.str() == Some("Combat") {
        return Some(StaticCond::DuringCombat);
    }
    crate::lower::period::static_window(c).map(|(p, t)| StaticCond::DuringWindow(p, t))
}

/// An `AllOf` static condition: a turn window with whose turn it is, or a compound gate.
fn all_of(c: &Value, s: &StaticAbility) -> Result<StaticCond, Refusal> {
    if let Some((p, t)) = crate::lower::period::static_window(c) {
        return Ok(StaticCond::DuringWindow(p, t));
    }
    tree::list(c, s)
}

/// [`read`] of `c`, or of what `c` asks of the defending player of the ability's source.
fn defender_or_read(c: &Value) -> Result<StaticCond, Refusal> {
    let Some(asked) = defender_as_you(c) else {
        // CR 105.1, 105.2: a colour that is the most common, or that all have.
        return crate::lower::shares::colours(c)?.map_or_else(|| read(c), Ok);
    };
    let since = fields::mark();
    if let Some(of) = of_defender(&crate::lower::flow::condition(&asked)?) {
        fields::read_rewritten(since, c, &asked);
        return Ok(of);
    }
    let (filter, n) = match read(&asked)? {
        StaticCond::ControlsWhere { filter, n } => (gate::unowned(&filter), n),
        StaticCond::ControlsAtLeast(t, n) => {
            (Filter::AllOf(vec![Filter::Permanent, Filter::Type(t)]), n)
        }
        _ => return Err(shape("defending player condition")),
    };
    fields::read_rewritten(since, c, &asked);
    Ok(StaticCond::DefenderControls {
        filter: Box::new(filter),
        n,
    })
}

/// A condition on what a player has beside permanents of a kind, `asked` of the defending player:
/// so many counters (CR 122.1), or as many permanents as any player (CR 506.2).
fn of_defender(asked: &Cond) -> Option<StaticCond> {
    let Cond::Compare(left, cmp, right) = asked else {
        return None;
    };
    match (left, cmp, right) {
        (Num::Expr(e), Cmp::Ge, Num::Fixed(n @ 1..=255)) => match &**e {
            Expr::PlayerCounters(k, PlayerSet::One(PlayerRef::You)) => {
                Some(StaticCond::DefenderCounters(*k, u8::try_from(*n).ok()?))
            }
            _ => None,
        },
        (Num::Count(_), Cmp::Ge | Cmp::Eq, Num::Expr(e)) => {
            match (&**e, measure_of(left.clone())) {
                (Expr::AmongPlayers(true, most, PlayerSet::All), Ok(own)) if *most == own => {
                    let Measure::Count(f) = own else {
                        return None;
                    };
                    Some(StaticCond::DefenderControlsMost(Box::new(f)))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// `v` with the defending player of the ability's source (CR 506.2) standing as the ability's
/// controller; `None` when it names no such player, or the controller beside them.
fn defender_as_you(v: &Value) -> Option<Value> {
    fn holds(v: &Value, k: &str) -> bool {
        match v {
            Value::Obj(m) => kind(v) == Some(k) || m.iter().any(|(_, x)| holds(x, k)),
            Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
            _ => false,
        }
    }
    fn swap(v: &Value) -> Value {
        if kind(v) == Some("DefendingPlayerOf") && kind(args(v)) == Some("Source") {
            let you = Value::Str("AbilityController".into());
            return Value::Obj(vec![("kind".into(), you)]);
        }
        match v {
            Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), swap(x))).collect()),
            Value::Arr(xs) => Value::Arr(xs.iter().map(swap).collect()),
            x => x.clone(),
        }
    }
    (holds(v, "DefendingPlayerOf") && !holds(v, "AbilityController")).then(|| swap(v))
}

/// What the source's defending player must control one of for the condition `c` to hold
/// (CR 506.2, 508.1c); any other condition refuses.
pub(in crate::lower) fn defender_controls_one(c: &Value) -> Result<Filter, Refusal> {
    match defender_or_read(c)? {
        StaticCond::DefenderControls { filter, n: 1 } => Ok(*filter),
        _ => Err(shape("defending player condition")),
    }
}

/// `c` as `flow::condition` reads it, where an effect or a trigger would ask it, in the gate the
/// layer walk has for it (CR 611.3a).
fn read(c: &Value) -> Result<StaticCond, Refusal> {
    let refuse = || format!("Condition::{}", kind(c).unwrap_or("?"));
    Ok(match crate::lower::flow::condition(c)? {
        Cond::Compare(left, cmp, Num::Fixed(v)) => gate::number(&left, cmp, v)?,
        Cond::Compare(left, Cmp::Gt, Num::Expr(most)) => {
            gate::most_in_hand(&left, &most).ok_or_else(refuse)?
        }
        // CR 122.6: what was done to the source this turn.
        Cond::Is(ObjRef::Source, f @ Filter::CountersPut { .. }) => {
            StaticCond::SourceMatches(Box::new(f))
        }
        // CR 726.2: "as long as you're the monarch".
        Cond::Holds(SeatDesignation::Monarch, PlayerRef::You) => StaticCond::YouAreMonarch,
        // CR 702.178a, 702.179e: "Max speed" on a static ability.
        Cond::MaxSpeed(PlayerRef::You) => StaticCond::MaxSpeed,
        // CR 702.131d: "as long as you have the city's blessing".
        Cond::Holds(SeatDesignation::CitysBlessing, PlayerRef::You) => StaticCond::CitysBlessing,
        // CR 702.195b: "as long as you have an enduring story".
        Cond::Holds(SeatDesignation::EnduringStory, PlayerRef::You) => StaticCond::EnduringStory,
        // CR 122.1f: an opponent has N or more poison counters (corrupted).
        Cond::OpponentCounters(k, Cmp::Ge, Num::Fixed(n @ 1..=255)) => {
            StaticCond::OpponentCountersAtLeast(k, u8::try_from(n).map_err(|_| refuse())?)
        }
        // CR 102.2, 109.4, 611.3a: while some opponent has more of what is counted.
        Cond::OpponentHasMore(m) => StaticCond::OpponentHasMore(m),
        _ => return Err(refuse()),
    })
}

/// `a` is the monarchy of the controller of the object the source is attached to.
fn host_monarch(a: &Value) -> bool {
    let who = a.get("player").unwrap_or(&Value::Null);
    keys_are(a, &["player", "state"])
        && a.get("state").and_then(Value::str) == Some("Monarch")
        && kind(who) == Some("ControllerOf")
        && kind(args(who)) == Some("AttachedTo")
        && kind(args(args(who))) == Some("Source")
}

/// The negation of the one condition `inner` lowers to (CR 611.3a, 508.1c, 509.1b).
fn negation(inner: &Value, s: &StaticAbility) -> Option<StaticCond> {
    let c = cond(inner, s).ok()?;
    // CR 508.1c, 509.1b, 702.131d: "unless you have the city's blessing", on attack and block
    // rules alone.
    let restricts = |x: &Change| {
        matches!(x, Change::Rule(r)
            if !super::super::rule::is_blocker_check(r) && !matches!(**r, Rule::NoCombatDamage))
    };
    (c != StaticCond::CitysBlessing || s.changes.iter().all(restricts)).then(|| negate(c))
}

/// Whether `x` is `SameObject` its source.
fn same_object_source(x: &Value) -> bool {
    kind(x) == Some("SameObject") && kind(args(x)) == Some("Source")
}

/// The constant `n` a `Compare` test asserts at least, or `None` for any other
/// comparison or value.
fn at_least(t: &Value) -> Option<u8> {
    constant_of(t, "GreaterOrEqual")
}

/// The constant of a `Compare` test of kind `comparison`.
fn constant_of(t: &Value, comparison: &str) -> Option<u8> {
    if !keys_are(t, &["comparison", "value"])
        || t.get("comparison").and_then(Value::str) != Some(comparison)
    {
        return None;
    }
    let v = t.get("value")?;
    (kind(v) == Some("Constant"))
        .then(|| v.get("args")?.int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

/// Whether the `Compare` of `a` asks that the controller's life be at most half their starting
/// life, rounded down (CR 107.1a, 119.1).
fn at_most_half_start(a: &Value) -> bool {
    use gx_ir::arith::{Expr, Round};
    let test = a.get("test").map(args).unwrap_or(&Value::Null);
    let half = test.get("value").and_then(crate::lower::arith::number);
    a.get("left")
        .is_some_and(|l| kind(l) == Some("PlayerNumber") && controller_life(args(l)))
        && kind(a.get("test").unwrap_or(&Value::Null)) == Some("Compare")
        && test.get("comparison").and_then(Value::str) == Some("LessOrEqual")
        && keys_are(test, &["comparison", "value"])
        && matches!(half, Some(Ok(Num::Expr(e))) if matches!(&*e, Expr::Div(n, d, Round::Down)
            if *n == Num::Expr(Box::new(Expr::StartingLife(PlayerRef::You))) && *d == Num::Fixed(2)))
}

/// The least `k` the condition `c` asks of the controller's life over their starting life, `None`
/// for any other condition.
pub(in crate::lower) fn over_start(c: &Value) -> Option<u8> {
    let a = args(c);
    let (left, t) = (a.get("left")?, a.get("test")?);
    if kind(c) != Some("Compare") || kind(t) != Some("Compare") {
        return None;
    }
    let k = starting_bonus(args(t))?;
    (kind(left) == Some("PlayerNumber") && controller_life(args(left))).then_some(k)
}

/// The least `k` a `Compare` test asks of the seat's life over its starting
/// life, or `None` for any other value (CR 119.1, 103.4): "at least `k` more
/// life than your starting life total" is the one constant over the recorded
/// start, "greater than or equal to your starting life total" is 0, and a
/// strict "greater than" asks one more (life totals are integers). A start for
/// another player, a difference or a second term is no condition this
/// lowering reads.
fn starting_bonus(t: &Value) -> Option<u8> {
    let strict = match t.get("comparison").and_then(Value::str) {
        Some("GreaterOrEqual") => 0,
        Some("Greater") if !crate::toggle::on("strict-start-life-reads-at-least") => 1,
        Some("Greater") => 0,
        _ => return None,
    };
    if !keys_are(t, &["comparison", "value"]) {
        return None;
    }
    let v = t.get("value")?;
    let (base, k) = if kind(v) == Some("StartingLife") {
        (v, 0)
    } else {
        let [base, bonus] = (kind(v) == Some("Add")).then(|| args(v).arr()).flatten()? else {
            return None;
        };
        if kind(bonus) != Some("Constant") {
            return None;
        }
        (base, bonus.get("args")?.int().filter(|k| *k != 0)?)
    };
    if kind(base) != Some("StartingLife") || kind(args(base)) != Some("AbilityController") {
        return None;
    }
    u8::try_from(k + strict).ok()
}

/// Whether `a` is `PlayerNumber` `Life` for the ability's controller
/// (CR 119.1).
fn controller_life(a: &Value) -> bool {
    keys_are(a, &["number", "player"])
        && a.get("number").and_then(Value::str) == Some("Life")
        && kind(a.get("player").unwrap_or(&Value::Null)) == Some("AbilityController")
}

/// The power `n` of "you control another creature with power `n` or greater",
/// when `c` is that "controls" reading (CR 508.1c, 509.1b).
fn other_power(c: &Value) -> Option<u8> {
    let v = crate::lower::flow::controls(c)?;
    if kind(v.player) != Some("AbilityController") || v.minimum != 1 {
        return None;
    }
    let mut creature = false;
    let mut other = false;
    let mut n = None;
    if kind(v.filter) != Some("AllOf") {
        return None;
    }
    for x in args(v.filter).arr()? {
        match kind(x) {
            Some("CardType") if !creature => creature = args(x).str()? == "Creature",
            Some("Not") if !other && same_object_source(args(x)) => other = true,
            Some("Property") if n.is_none() => n = Some(power_at_least(args(x))?),
            _ => return None,
        }
    }
    (creature && other).then_some(n?)
}

/// The power `n` a `Property` `Power` test asserts at least, or `None`.
fn power_at_least(a: &Value) -> Option<u8> {
    if !keys_are(a, &["property", "test"]) || a.get("property")?.str()? != "Power" {
        return None;
    }
    let t = a.get("test")?;
    (kind(t) == Some("Compare"))
        .then(|| at_least(args(t)))
        .flatten()
}

/// The "unless" holds only for a static whose every change is its own attack
/// or block restriction (CR 508.1c, 509.1b): the restriction always applies,
/// and combat lifts it at declaration.
fn unless(s: &StaticAbility) -> Result<(), Refusal> {
    let restricted = |c: &Change| match c {
        Change::Rule(r) => matches!(**r, Rule::CantAttack | Rule::CantBlock),
        _ => false,
    };
    if s.scope != Scope::This || s.changes.is_empty() || !s.changes.iter().all(restricted) {
        return Err(shape("unless static"));
    }
    Ok(())
}
