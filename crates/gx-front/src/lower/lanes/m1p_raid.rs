//! `gx-front::lower::lanes::m1p_raid`: the M1P-5b lane's lowering, its
//! trigger half. "Whenever you attack" (CR 508.3d: it triggers when its
//! controller declares one or more attackers, once for the declaration)
//! lowers to [`TriggerEvent::AttacksWith`] with any attacker and a minimum of
//! one, the counted declaration `ability::event` lowers for "whenever you attack with
//! one or more Elves". The release spells it `Player { event: Attacks,
//! objects: null, players }`; objects set, or players that do not lower,
//! refuse by shape.
//!
//! Its condition half, raid: "if you attacked this turn" (CR 508.1, 508.4,
//! 603.4) is an `EventHistory` of the same event, its controller's, measure
//! `Occurrences`, window `ThisTurn`; it lowers to the number
//! [`Expr::TurnHistory`] of [`History::Attacked`] for the controller, which
//! the condition compares ("at least one"). Another player, measure or
//! window refuses by shape.
//!
//! "The creatures you attacked with this turn" is `attacked_count`'s.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Cmp;
use gx_ir::value::Value as Num;

/// This lane's hooks: the player's attack as a trigger event, and its history as
/// a number.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    number: Some(number),
    triggered: Some(triggered),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The `Player` event spec of an attack, if `v` is one.
fn player_attacks(v: &Value) -> Option<&Value> {
    v.get("Player")
        .filter(|p| at(p, "event").str() == Some("Attacks"))
}

/// `{"Player": {"event": "Attacks", ..}}`: this lane's event.
fn event(v: &Value) -> Answer<TriggerEvent> {
    player_attacks(v).map(attacks)
}

/// "Whenever [players] attack" (CR 508.3d): the declaration of one or more
/// attackers by a player of `players`, any attacking creature counted
/// (CR 508.1a).
fn attacks(p: &Value) -> Result<TriggerEvent, Refusal> {
    if !at(p, "objects").is_null() {
        return Err(shape("player attacks objects"));
    }
    // Test-only wrong lowerings (docs/hld/16-scenarios.md, "Oracle faces").
    if crate::toggle::on("player-attacks-per-attacker") {
        return Ok(TriggerEvent::Attacks(Filter::Any));
    }
    let players = if crate::toggle::on("player-attacks-any-player") {
        PlayerSet::All
    } else {
        player_set(at(p, "players"))?
    };
    Ok(TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Any,
        min: 1,
    })
}

/// The attackers that the intervening "if" `c` asks for, one filter for each count of this combat's attackers that has to
/// be one or more (CR 508.1b, 506.4, 603.4): the attacking player attacked you and/or a planeswalker you control, or
/// objects of a kind attacked ("a Pirate and a Vehicle attacked this combat": one may be both). `None` for any other.
fn attacked(c: &Value) -> Answer<Vec<Filter>> {
    if kind(c) == Some("AllOf") {
        let each = args(c).arr()?.iter().map(attacked);
        return each
            .collect::<Option<Result<Vec<_>, _>>>()
            .map(|r| r.map(|v| v.concat()));
    }
    let h = (kind(c) == Some("Compare")).then(|| args(c))?;
    let (left, t) = (at(h, "left"), at(h, "test"));
    let hist = args(left);
    let counts = kind(left) == Some("EventHistory")
        && at(hist, "measure").str() == Some("Occurrences")
        && at(hist, "window").str() == Some("ThisCombat")
        && kind(t) == Some("Compare")
        && at(args(t), "comparison").str() == Some("GreaterOrEqual")
        && kind(at(args(t), "value")) == Some("Constant")
        && at(args(t), "value").get("args").and_then(Value::int) == Some(1);
    let of = counts.then(|| at(hist, "event"))?;
    if let Some(o) = of.get("Object") {
        return (at(o, "event").str() == Some("Attacks") && o.obj()?.len() == 2)
            .then(|| Ok(vec![filter(at(o, "objects"))?]));
    }
    let atk = of.get("Attack")?;
    let one = |v: &Value, who: &str| kind(v) == Some("One") && kind(args(v)) == Some(who);
    let one_walkers = |v: &Value| {
        matches!(v.obj(), Some([(k, set)]) if k == "PlayersAndPlaneswalkers" && one(set, "AbilityController"))
    };
    (kind(at(atk, "attackers")) == Some("Any")
        && one(at(atk, "by"), "EventSubject")
        && one_walkers(at(atk, "defenders")))
    .then(|| Ok(vec![Filter::AttackingPlayerOrWalker(Relation::You)]))
}

/// A trigger on an opponent attacking you and/or a planeswalker you control
/// (CR 508.3d, 508.1b, 603.4): the declaration of attackers by a
/// player of the set, with one or more of the attackers attacking the
/// controller or a planeswalker they control ([`Filter::AttackingPlayerOrWalker`]).
/// The history is of the declaration and nothing undoes it, so it is asked as
/// the attackers are declared only ([`Cond::OnEvent`]). Any other shape keeps its refusal.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let p = player_attacks(ev)?;
    let each = match attacked(at(x, "intervening_if"))? {
        Ok(each) => each,
        Err(e) => return Some(Err(e)),
    };
    let Value::Obj(members) = x else { return None };
    let rest = Value::Obj(
        members
            .iter()
            .map(|(k, v)| match k.as_str() {
                "intervening_if" => (k.clone(), Value::Null),
                _ => (k.clone(), v.clone()),
            })
            .collect(),
    );
    Some(shared_triggered(&rest, ev).and_then(|a| match a {
        Ability::Triggered {
            event: event @ TriggerEvent::AttacksWith { .. },
            mut body,
        } if at(p, "objects").is_null() => {
            // The row folds these counts into its own trigger-time count.
            let some = |of: Filter| {
                let attacking = ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![Filter::Permanent, of, Filter::Attacking]),
                };
                Cond::Compare(Num::Count(Box::new(attacking)), Cmp::Ge, Num::Fixed(1))
            };
            // Wrong lowering (scenario mutant): the first kind is enough.
            let mut all: Vec<Cond> = each.into_iter().map(some).collect();
            if crate::toggle::on("attacked-by-the-first-kind-alone") {
                all.truncate(1);
            }
            let asked = match all.pop() {
                Some(one) if all.is_empty() => one,
                Some(last) => {
                    all.push(last);
                    Cond::All(all)
                }
                None => return Err(shape("attack history")),
            };
            body.effects.insert(
                0,
                Effect::Intervening(if crate::toggle::on("attacked-you-asked-again") {
                    asked
                } else {
                    Cond::OnEvent(Box::new(asked))
                }),
            );
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("attack history")),
    }))
}

/// The `EventHistory` arguments `h`, if they count the player's attacks.
pub(in crate::lower) fn attack_history(v: &Value) -> Option<&Value> {
    (kind(v) == Some("EventHistory"))
        .then(|| args(v))
        .filter(|h| player_attacks(at(h, "event")).is_some())
}

/// "Times you attacked this turn" (CR 508.1): `EventHistory { event: Player {
/// Attacks, objects: null, players: One(AbilityController) }, measure:
/// Occurrences, window: ThisTurn }`, lowered to the controller's
/// [`History::Attacked`] this turn. `None` for any other number.
fn number(v: &Value) -> Answer<Num> {
    attack_history(v).map(raid)
}

/// Checks the attack history `h`, naming the first part that is not the
/// one shape.
fn raid(h: &Value) -> Result<Num, Refusal> {
    if at(h, "measure").str() != Some("Occurrences") {
        return Err(shape("attack history measure"));
    }
    if at(h, "window").str() != Some("ThisTurn") {
        return Err(shape("attack history window"));
    }
    let p = player_attacks(at(h, "event")).map_or(&Value::Null, |p| p);
    if !at(p, "objects").is_null() {
        return Err(shape("player attacks objects"));
    }
    let you = at(p, "players");
    if kind(you) != Some("One") || kind(args(you)) != Some("AbilityController") {
        return Err(shape("attack history players"));
    }
    Ok(your_attackers())
}

/// How many creatures you declared as attackers this turn.
fn your_attackers() -> Num {
    Num::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::Attacked,
    )))
}
