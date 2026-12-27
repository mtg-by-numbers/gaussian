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
//! window refuses by shape. The kind `PlayerEvent::Attacks` is exempted only
//! inside an ability in which every use of it is that trigger event or that
//! history ([`exempt`]).
//!
//! As an activated ability's condition ("activate only if you attacked this
//! turn", "... with two or more creatures this turn"), the history is
//! [`ActCond::TurnHistory`] of [`History::Attacked`] ([`activation`]).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{ActCond, Ability, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Cmp;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none; the
/// one it needs is [`exempt`]ed inside the trigger shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the player's attack as a trigger event, its history as
/// a number, and the census exemption.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    number: Some(number),
    triggered: Some(triggered),
    exempt: Some(exempt),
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

/// Whether intervening "if" `c` is that the attacking player of the event attacked you
/// and/or a planeswalker you control, this combat, at least
/// once (CR 508.1b, 506.4, 603.4): `Compare(EventHistory(Attack { attackers
/// Any, by EventSubject, defenders PlayersAndPlaneswalkers(You) }, Occurrences,
/// ThisCombat), GreaterOrEqual 1)`.
fn attacked_you(c: &Value) -> bool {
    let Some(h) = (kind(c) == Some("Compare")).then(|| args(c)) else {
        return false;
    };
    let left = at(h, "left");
    let t = at(h, "test");
    let hist = args(left);
    let atk = at(at(hist, "event"), "Attack");
    let one = |v: &Value, who: &str| kind(v) == Some("One") && kind(args(v)) == Some(who);
    let one_walkers = |v: &Value| {
        matches!(v.obj(), Some([(k, set)]) if k == "PlayersAndPlaneswalkers" && one(set, "AbilityController"))
    };
    kind(left) == Some("EventHistory")
        && at(hist, "measure").str() == Some("Occurrences")
        && at(hist, "window").str() == Some("ThisCombat")
        && kind(at(atk, "attackers")) == Some("Any")
        && one(at(atk, "by"), "EventSubject")
        && one_walkers(at(atk, "defenders"))
        && kind(t) == Some("Compare")
        && at(args(t), "comparison").str() == Some("GreaterOrEqual")
        && kind(at(args(t), "value")) == Some("Constant")
        && at(args(t), "value").get("args").and_then(Value::int) == Some(1)
}

/// A trigger on an opponent attacking you and/or a planeswalker you control
/// (CR 508.3d, 508.1b, 603.4): the declaration of attackers by a
/// player of the set, with one or more of the attackers attacking the
/// controller or a planeswalker they control ([`Filter::AttackingPlayerOrWalker`]).
/// The history is of the declaration and nothing undoes it, so it is asked as
/// the attackers are declared only. Any other shape keeps its refusal.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let p = player_attacks(ev)?;
    if !attacked_you(at(x, "intervening_if")) {
        return None;
    }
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
            // The row folds this count into its own trigger-time count.
            let attacking = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![
                    Filter::Permanent,
                    Filter::AttackingPlayerOrWalker(Relation::You),
                    Filter::Attacking,
                ]),
            };
            body.effects.insert(
                0,
                Effect::Intervening(Cond::Compare(
                    Num::Count(Box::new(attacking)),
                    Cmp::Ge,
                    Num::Fixed(1),
                )),
            );
            Ok(Ability::Triggered { event, body })
        }
        _ => Err(shape("attack history")),
    }))
}

/// The `EventHistory` arguments `h`, if they count the player's attacks.
fn attack_history(v: &Value) -> Option<&Value> {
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
    Ok(Num::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::Attacked,
    ))))
}

/// Whether `v` is a triggered ability, or a delayed trigger an ability creates
/// (CR 603.7), whose event is the player's attack, bare or with a condition on
/// the event ("whenever you attack while ...", CR 603.2, 603.4).
fn event_use(v: &Value) -> bool {
    if !matches!(kind(v), Some("Triggered" | "CreateTrigger")) {
        return false;
    }
    let ev = at(args(v), "event");
    let ev = ev.get("Filtered").map_or(ev, |f| at(f, "event"));
    player_attacks(ev).is_some()
}

/// Counts in `v`: `[uses of the player's attack event, uses that are a
/// triggered ability's own event or an attack history]`.
fn tally(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    if event_use(v) {
        n[1] += 1;
    }
    if attack_history(v).is_some() {
        n[1] += 1;
    }
    for (k, x) in members {
        if k == "Player" && at(x, "event").str() == Some("Attacks") {
            n[0] += 1;
        }
        tally(x, n);
    }
}

/// Whether `k` is the player's attack event and every use of it in ability
/// `a` is a triggered ability's event (CR 508.3d) or an attack history
/// (CR 508.1): [`number`] refuses a history of another shape by name.
fn exempt(a: &Value, k: &str) -> bool {
    // The window of the one history `triggered` lowers (CR 506.4, 508.1b).
    if k == "HistoryWindow::ThisCombat" {
        return kind(a) == Some("Triggered")
            && player_attacks(at(args(a), "event")).is_some()
            && attacked_you(at(args(a), "intervening_if"));
    }
    if k != "PlayerEvent::Attacks" {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}

/// "Activate only if you attacked this turn" and "only if you attacked with N
/// or more creatures this turn" (CR 602.5b, 508.1a, 508.4): an attack history
/// of the ability's controller this turn against a constant, lowered to
/// [`ActCond::TurnHistory`] of [`History::Attacked`], the creatures the
/// activator declared as attackers this turn. The player's attack ([`raid`])
/// at least once is one attacker or more; the creatures' attack
/// (`Object { Attacks, objects: AllOf[Creature, ControlledBy(you)] }`, every
/// attacker being a creature, CR 508.1a) is N or more. `None` for any other
/// left side; another measure, window, player, object filter or comparison
/// refuses.
pub fn activation(left: &Value, cmp: Cmp, v: i32) -> Answer<ActCond> {
    let refuse = || shape("activation limits");
    if let Some(h) = attack_history(left) {
        return Some(raid(h).and_then(|_| match (cmp, v) {
            (Cmp::Ge, 1) | (Cmp::Gt, 0) => Ok(attacked(1)),
            _ => Err(refuse()),
        }));
    }
    let h = (kind(left) == Some("EventHistory")).then(|| args(left))?;
    let o = at(h, "event")
        .get("Object")
        .filter(|o| at(o, "event").str() == Some("Attacks"))?;
    let measure = at(h, "measure").str() == Some("Occurrences");
    let window = at(h, "window").str() == Some("ThisTurn");
    let yours = |f: &Filter| {
        matches!(f, Filter::AllOf(v) if v.len() == 2
            && v.contains(&Filter::Type(CardType::Creature))
            && v.contains(&Filter::Controller(Relation::You)))
    };
    Some(match (filter(at(o, "objects")), u8::try_from(v)) {
        (Err(e), _) => Err(e),
        (Ok(f), Ok(n @ 1..)) if measure && window && cmp == Cmp::Ge && yours(&f) => {
            Ok(attacked(n))
        }
        _ => Err(refuse()),
    })
}

/// The controller declared `n` or more attackers this turn.
fn attacked(n: u8) -> ActCond {
    ActCond::TurnHistory {
        who: PlayerSet::One(PlayerRef::You),
        history: History::Attacked,
        cmp: Cmp::Ge,
        n,
    }
}
