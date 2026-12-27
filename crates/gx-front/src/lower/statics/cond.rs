//! `gx-front::lower::statics::cond`: the conditions of a `Conditional` static
//! (CR 611.3a), moved out of [`super`] unchanged.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{SELF_TYPES, cond_keys, gate, keys_are, object, tree};
use crate::fields::attempt;
use crate::json::Value;
use crate::lower::filter::card_type;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::History;
use gx_ir::change::Change;
use gx_ir::filter::CardType;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// The one condition `c` lowers to, or its `Condition::` kind refusal; a kind
/// this module reads but in a shape it does not keeps that kind's refusal, or
/// the shape the shape rules name.
pub(super) fn cond(c: &Value, s: &StaticAbility) -> Result<StaticCond, Refusal> {
    let refuse = || format!("Condition::{}", kind(c).unwrap_or("?"));
    let a = args(c);
    // "As long as you control ...", a count of one card type or a commander
    // you own.
    if let Some(v) = crate::lower::flow::controls(c) {
        return controls(&v);
    }
    match kind(c) {
        // A condition on an object: the source's own state, or the object it
        // is attached to (`object`).
        Some("ObjectMatches") => object::matches(a)?.ok_or_else(refuse),
        // "During your turn" (CR 102.1, 500.1, 611.3a): the static's controller
        // is the active player. Another player's turn is no lowering here.
        Some("PlayerIsActive") if kind(a) == Some("AbilityController") => {
            Ok(StaticCond::DuringYourTurn)
        }
        // CR 702.178a, 702.179e: "Max speed — ..." on a static ability.
        Some("PlayerState") if crate::lower::lanes::m1_l17::is_max_speed_you(a) => {
            Ok(StaticCond::MaxSpeed)
        }
        // CR 702.131d: "as long as you have the city's blessing".
        Some("PlayerState") if crate::lower::lanes::m1_l17::is_blessed_you(a) => {
            Ok(StaticCond::CitysBlessing)
        }
        // CR 726, 303.4: the controller of the source's host is the monarch.
        Some("PlayerState") if host_monarch(a) => Ok(StaticCond::HostControllerIsMonarch),
        // CR 700.13, 700.11, 611.3a, 500.4: a crime or a descent this turn.
        Some("PlayerState") => turn_tally(a).ok_or_else(refuse),
        // CR 122.1f, 611.3a: an opponent has N or more poison counters
        // (corrupted).
        Some("ExistsPlayer") => {
            // CR 611.3a, 109.4: an opponent (any player) controls a matching object.
            if let Some(g) = gate::exists_controls(c) {
                return Ok(g);
            }
            // CR 102.1, 500.1: "during turns other than yours".
            if let Some(g) = gate::other_turn(c) {
                return Ok(g);
            }
            let Some(res) = crate::lower::lanes::m1_l17::opponent_counters_exists(c) else {
                return attempt(|| tree::some_player(c, s)).ok_or_else(refuse);
            };
            match res? {
                gx_ir::flow::Cond::OpponentCounters(
                    k,
                    gx_ir::value::Cmp::Ge,
                    gx_ir::value::Value::Fixed(n),
                ) => {
                    let n = u8::try_from(n)
                        .ok()
                        .filter(|&n| n >= 1)
                        .ok_or_else(refuse)?;
                    Ok(StaticCond::OpponentCountersAtLeast(k, n))
                }
                _ => Err(refuse()),
            }
        }
        // The `Not` around that count is the "unless" lift of the static's own
        // attack and block restrictions (CR 508.1c, 509.1b).
        Some("Not") => {
            if let Some(n) = other_power(a) {
                unless(s)?;
                return Ok(StaticCond::NoOtherPower(n));
            }
            negation(a, s)
                .or_else(|| attempt(|| tree::negated(a, s)))
                .ok_or_else(refuse)
        }
        // A number comparison: a controller's count of one card type
        // (CR 611.3a) or their life total (CR 119.1).
        Some("Compare") => compare(c).or_else(|e| attempt(|| tree::compare(c, s)).ok_or(e)),
        // CR 611.3a, 608.2c: more than one condition.
        Some("AllOf" | "AnyOf") => tree::list(c, s),
        _ => Err(refuse()),
    }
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

/// A crime or a descent of the controller this turn is their own tally of
/// the turn, of at least one (CR 700.13, 700.11, 500.4); `None` for any other
/// player state.
fn turn_tally(a: &Value) -> Option<StaticCond> {
    use crate::lower::lanes::m1_l17::{is_committed_crime_you, is_descended_you};
    if is_committed_crime_you(a) {
        // Wrong, for the scenarios: the tally of a descent, or no minimum.
        Some(match () {
            () if crate::toggle::on("tally-static-reads-descended") => {
                StaticCond::TurnHistory(History::Descended, 1)
            }
            () if crate::toggle::on("tally-static-no-minimum") => {
                StaticCond::TurnHistory(History::Crimes, 0)
            }
            () => StaticCond::TurnHistory(History::Crimes, 1),
        })
    } else if is_descended_you(a) {
        Some(StaticCond::TurnHistory(History::Descended, 1))
    } else {
        None
    }
}

/// The negation of the one condition `inner` lowers to (CR 611.3a, 508.1c,
/// 509.1b): one level, over a count of the controller's permanents, their
/// life, cards in their graveyard, their tally of the turn or a test of the
/// source, the conditions the layer walk decides. A negated `Not`, union of
/// conditions or test of another player's board is no reading: `None`.
fn negation(inner: &Value, s: &StaticAbility) -> Option<StaticCond> {
    if kind(inner) == Some("Not") {
        return None;
    }
    match cond(inner, s).ok()? {
        c @ (StaticCond::ControlsAtLeast(..)
        | StaticCond::ControlsWhere { .. }
        | StaticCond::LifeAtLeast(_)
        | StaticCond::LifeOverStart(_)
        | StaticCond::YardAtLeast { .. }
        | StaticCond::YardTypesAtLeast(_)
        | StaticCond::HandAtLeast(_)
        | StaticCond::DevotionAtLeast(..)
        | StaticCond::TurnHistory(..)
        | StaticCond::Watched(..)
        | StaticCond::SourceMatches(_)) => Some(StaticCond::Not(Box::new(c))),
        // CR 508.1c, 509.1b, 702.131d: "unless you have the city's blessing", on
        // attack and block rules alone.
        c @ StaticCond::CitysBlessing
            if s.changes.iter().all(|x| {
                matches!(
                    x,
                    Change::Rule(r)
                        if !super::super::rule::is_blocker_check(r)
                            && !matches!(**r, Rule::NoCombatDamage)
                )
            }) =>
        {
            Some(StaticCond::Not(Box::new(c)))
        }
        _ => None,
    }
}

/// The count or commander condition a "controls" reading `v` names, or its
/// kind refusal (CR 611.3a, 903.3; the name is the parser's until schema 238).
fn controls(v: &crate::lower::flow::Controls<'_>) -> Result<StaticCond, Refusal> {
    let refuse = || "Condition::Controls".to_owned();
    if kind(v.player) != Some("AbilityController") {
        return Err(refuse());
    }
    let n = u8::try_from(v.minimum).map_err(|_| refuse())?;
    let f = v.filter;
    if n == 1 && commander_you_own(f) {
        return Ok(StaticCond::ControlsCommander);
    }
    // CR 611.3a, 109.4: any other filter is counted whole (`gate`).
    counted_type(f).map_or_else(
        |_| gate::controls_where(f, n),
        |t| Ok(StaticCond::ControlsAtLeast(t, n)),
    )
}

/// Whether `f` is "a commander you own" (CR 903.3): `State/Commander` and
/// `OwnedBy` the ability's controller, in either order.
fn commander_you_own(f: &Value) -> bool {
    let xs = (kind(f) == Some("AllOf"))
        .then(|| args(f).arr())
        .flatten()
        .unwrap_or(&[]);
    xs.len() == 2
        && xs
            .iter()
            .any(|x| kind(x) == Some("State") && args(x).str() == Some("Commander"))
        && xs.iter().any(owned_by_controller)
}

/// Whether `x` is `OwnedBy` the ability's controller: the one player, not a
/// set the controller names (their opponents own other commanders, CR 903.3).
fn owned_by_controller(x: &Value) -> bool {
    kind(x) == Some("OwnedBy")
        && kind(args(x)) == Some("One")
        && kind(args(args(x))) == Some("AbilityController")
}

/// The one card type a `Controls` count names: a bare `CardType`, or an
/// `AllOf` of one, optionally excluding the source. The exclusion is dropped
/// only when the source is not of that type (CR 611.3a).
fn counted_type(f: &Value) -> Result<CardType, Refusal> {
    let refuse = || "Condition::Controls".to_owned();
    let (node, other) = match kind(f) {
        Some("CardType") => (f, false),
        Some("AllOf") => {
            let mut node = None;
            let mut other = false;
            for x in args(f).arr().unwrap_or(&[]) {
                match kind(x) {
                    Some("CardType") if node.is_none() => node = Some(x),
                    Some("Not") if !other && same_object_source(args(x)) => other = true,
                    _ => return Err(refuse()),
                }
            }
            (node.ok_or_else(refuse)?, other)
        }
        _ => return Err(refuse()),
    };
    let t = card_type(args(node).str().unwrap_or("?")).map_err(|_| refuse())?;
    if other && SELF_TYPES.with(|types| types.borrow().contains(&t)) {
        return Err(refuse());
    }
    Ok(t)
}

/// Whether `x` is `SameObject` its source.
fn same_object_source(x: &Value) -> bool {
    kind(x) == Some("SameObject") && kind(args(x)) == Some("Source")
}

/// The `Compare` conditions this module reads (CR 611.3a, 119.1), or the
/// shape a counted set without its controller clause keeps.
fn compare(c: &Value) -> Result<StaticCond, Refusal> {
    let a = args(c);
    let refuse = || "Condition::Compare".to_owned();
    cond_keys(a, &["left", "test"])?;
    let t = a.get("test").unwrap_or(&Value::Null);
    if kind(t) != Some("Compare") {
        return Err(refuse());
    }
    let left = a.get("left").unwrap_or(&Value::Null);
    if let Some(n) = at_least(args(t)) {
        return match kind(left) {
            Some("CountObjects") => gate::yard_at_least(left, n)
                .or_else(|| gate::hand_at_least(left, n))
                .unwrap_or_else(|| counted_control(left, n)),
            // CR 205.2a, 709.4: the card types among cards in your graveyard.
            Some("CountDistinct") => {
                gate::yard_types_at_least(left, n).unwrap_or_else(|| Err(refuse()))
            }
            Some("PlayerNumber") => life_at_least(args(left), n),
            Some("CountManaSymbols") => gate::devotion_at_least(left, n),
            // CR 611.3a, 500.4: a this-turn count of the controller's own.
            Some("EventHistory") => gate::turn_history(left, n).unwrap_or_else(|| Err(refuse())),
            _ => Err(refuse()),
        };
    }
    // "At most `n`" is the negation of "at least `n + 1`" (CR 611.3a): the
    // controller's hand and life.
    if let Some((n, exactly)) = at_most(args(t)) {
        return at_most_of(left, n, exactly);
    }
    // "Less than `n`" is the negation of "at least `n`" (CR 700.5).
    if let Some(n) = less_than(args(t))
        && kind(left) == Some("CountManaSymbols")
    {
        return gate::devotion_at_least(left, n).map(|c| StaticCond::Not(Box::new(c)));
    }
    // A threshold over the seat's recorded start (CR 119.1, 103.4): the bonus
    // is a constant, and only the controller's own life total reads it.
    over_start(c)
        .map(StaticCond::LifeOverStart)
        .ok_or_else(refuse)
}

/// "At most `n`" of the controller's hand (or "exactly 0" of it) or life
/// (CR 611.3a, 402.1, 119.1): `Not` of the same gate at least `n + 1`. The
/// count byte holds the flag of the negation, so `n + 1` is at most 127.
fn at_most_of(left: &Value, n: u8, exactly: bool) -> Result<StaticCond, Refusal> {
    let refuse = || "Condition::Compare".to_owned();
    let k = n.checked_add(1).filter(|k| *k <= 127).ok_or_else(refuse)?;
    let at_least = match kind(left) {
        Some("CountObjects") => gate::hand_at_least(left, k).ok_or_else(refuse)??,
        // Life is not "exactly" anything here.
        Some("PlayerNumber") if !exactly => life_at_least(args(left), k)?,
        _ => return Err(refuse()),
    };
    Ok(StaticCond::Not(Box::new(at_least)))
}

/// The constant `n` a `Compare` test asserts at most (`false`), or that the
/// count is exactly zero (`true`, "no cards in hand": at most 0), or `None`
/// for any other comparison or value.
fn at_most(t: &Value) -> Option<(u8, bool)> {
    if !keys_are(t, &["comparison", "value"]) {
        return None;
    }
    let v = t.get("value")?;
    let n = (kind(v) == Some("Constant"))
        .then(|| v.get("args")?.int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())?;
    match t.get("comparison").and_then(Value::str)? {
        "LessOrEqual" => Some((n, false)),
        "Equal" if n == 0 => Some((0, true)),
        _ => None,
    }
}

/// The constant `n` a `Compare` test asserts at least, or `None` for any other
/// comparison or value.
fn at_least(t: &Value) -> Option<u8> {
    constant_of(t, "GreaterOrEqual")
}

/// The constant `n` a `Compare` test asserts a number is less than; the count
/// byte of a negated gate holds at most 127.
fn less_than(t: &Value) -> Option<u8> {
    constant_of(t, "Less").filter(|n| *n <= 127)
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

/// A battlefield set of one card type its controller controls, as a
/// `CountObjects` left side (CR 611.3a): the controller clause is what makes
/// it the controller's count, so without it the shape refuses.
fn counted_control(v: &Value, n: u8) -> Result<StaticCond, Refusal> {
    let refuse = || shape("static count");
    let set = args(v);
    let a = args(set);
    let scope = a.get("scope").unwrap_or(&Value::Null);
    if kind(set) != Some("Zone")
        || scope.get("Shared").and_then(Value::str) != Some("Battlefield")
        || a.get("kind").and_then(Value::str) != Some("Permanent")
    {
        return Err(refuse());
    }
    let f = a.get("filter").unwrap_or(&Value::Null);
    if let Some(g) = gate::anyones(f, n) {
        return Ok(g);
    }
    if kind(f) != Some("AllOf") {
        return Err(refuse());
    }
    let (mut node, mut controlled) = (None, false);
    for x in args(f).arr().unwrap_or(&[]) {
        match kind(x) {
            Some("CardType") if node.is_none() => node = Some(x),
            Some("ControlledBy")
                if !controlled && kind(args(args(x))) == Some("AbilityController") =>
            {
                controlled = true;
            }
            _ => return counted_where(f, n),
        }
    }
    match (node, controlled) {
        (Some(node), true) => card_type(args(node).str().unwrap_or("?"))
            .map(|t| StaticCond::ControlsAtLeast(t, n))
            .map_err(|_| refuse()),
        _ => Err(refuse()),
    }
}

/// Delegates non-bare-type battlefield counts ("you control") to `gate::controls_where`.
fn counted_where(f: &Value, n: u8) -> Result<StaticCond, Refusal> {
    let yours = |x: &Value| {
        kind(x) == Some("ControlledBy")
            && kind(args(args(x))) == Some("AbilityController")
            && kind(args(x)) == Some("One")
    };
    let items = args(f).arr().unwrap_or(&[]);
    let ctl = items.iter().filter(|x| kind(x) == Some("ControlledBy"));
    if ctl.clone().count() != 1 || !ctl.clone().all(yours) {
        return Err(shape("static count"));
    }
    let mut rest: Vec<Value> = items.iter().filter(|x| !yours(x)).cloned().collect();
    if rest.is_empty() {
        return Err(shape("static count"));
    }
    let inner = match rest.len() {
        1 => rest.remove(0),
        _ => Value::Obj(vec![
            ("kind".into(), Value::Str("AllOf".into())),
            ("args".into(), Value::Arr(rest)),
        ]),
    };
    gate::controls_where(&inner, n)
}

/// Whether `a` is `PlayerNumber` `Life` for the ability's controller
/// (CR 119.1).
fn controller_life(a: &Value) -> bool {
    keys_are(a, &["number", "player"])
        && a.get("number").and_then(Value::str) == Some("Life")
        && kind(a.get("player").unwrap_or(&Value::Null)) == Some("AbilityController")
}

/// "You have at least `n` life" (CR 119.1).
fn life_at_least(a: &Value, n: u8) -> Result<StaticCond, Refusal> {
    if !controller_life(a) {
        return Err("Condition::Compare".to_owned());
    }
    Ok(StaticCond::LifeAtLeast(n))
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
