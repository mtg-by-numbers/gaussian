//! Keywords that are one triggered ability of a creature in combat, over parts
//! the engine has: melee (CR 702.121a), rampage (702.23a), ingest (702.115a),
//! poisonous (702.70a) and provoke (702.39a). Every instance is its own ability
//! (702.121b, 702.23c, 702.115b, 702.70b, 702.39b). A number that is not a
//! positive constant, or a part the keyword does not print, refuses
//! `engine:mechanic <name>`.

use super::super::{Refusal, null};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::dmgtrig::{DamageEvent, DamageKind, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::rule::Rule;
use gx_ir::value::{Cmp, Value as Num};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Melee", "Rampage", "Ingest", "Poisonous", "Provoke"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let unit = plain && null(x.get("amount"));
    let n = super::amount(x).filter(|_| plain);
    let ab = match (name, n) {
        ("Melee", _) if unit => Some(melee()),
        ("Rampage", Some(n)) => Some(rampage(n)),
        ("Ingest", _) if unit => Some(hits_player(Effect::Library(Box::new(Library::ExileTop {
            player: PlayerRef::EventSubject,
            n: Num::Fixed(1),
        })))),
        ("Poisonous", Some(n)) => Some(hits_player(Effect::PutPlayerCounters {
            players: PlayerSet::One(PlayerRef::EventSubject),
            counter: Counter::Poison,
            count: Num::Fixed(n),
        })),
        ("Provoke", _) if unit => Some(provoke()),
        _ => None,
    };
    Some(ab.ok_or_else(|| format!("engine:mechanic {name}")))
}

/// A trigger on `event` with these targets and effects.
fn trigger(event: TriggerEvent, targets: Vec<Target>, effects: Vec<Effect>) -> Ability {
    Ability::Triggered {
        event,
        body: Body {
            targets,
            effects,
            ..Default::default()
        },
    }
}

/// `change` on the object `on` while `duration` lasts.
fn continuous(on: ObjRef, duration: Duration, change: Change) -> Effect {
    Effect::Continuous(Continuous {
        duration,
        changes: vec![change],
        on: Recipient::Objects(ObjSet::One(on)),
    })
}

/// This creature gets +n/+n until end of turn, `n` read as the trigger resolves
/// (CR 608.2h, 702.23b).
fn grows(n: Num) -> Effect {
    let pump = Change::PumpExpr {
        power: n.clone(),
        toughness: n,
    };
    continuous(ObjRef::Source, Duration::EndOfTurn, pump)
}

/// CR 702.121a: an attack trigger, +1/+1 for each opponent attacked this combat.
fn melee() -> Ability {
    let n = Expr::OpponentsAttackedThisCombat(PlayerRef::You);
    let effects = vec![grows(Num::Expr(Box::new(n)))];
    trigger(super::attacks(), Vec::new(), effects)
}

/// CR 702.23a: once blocked, +N/+N for each creature blocking it past the
/// first; nothing when the blockers have gone.
fn rampage(n: i32) -> Ability {
    let blockers = Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::BlockingObject(ObjRef::Source),
        ]),
    }));
    let past_first = Num::Expr(Box::new(Expr::Sub(blockers.clone(), Num::Fixed(1))));
    let bonus = Num::Expr(Box::new(Expr::Mul(past_first, Num::Fixed(n))));
    let grown = Effect::If {
        cond: Cond::Compare(blockers, Cmp::Ge, Num::Fixed(2)),
        then: vec![grows(bonus)],
        otherwise: Vec::new(),
    };
    let me = Filter::SameObject(ObjRef::Source);
    trigger(TriggerEvent::BecomesBlocked(me), Vec::new(), vec![grown])
}

/// `effect` once this creature deals combat damage to a player, who is the
/// event's subject (CR 702.115a, 702.70a).
fn hits_player(effect: Effect) -> Ability {
    let event = TriggerEvent::Damage(Box::new(DamageEvent {
        sources: Filter::SameObject(ObjRef::Source),
        recipients: Recipients::Players(PlayerSet::All),
        kind: DamageKind::Combat,
        subject: Subject::Recipient,
        per: Per::SourceRecipient,
    }));
    trigger(event, Vec::new(), vec![effect])
}

/// CR 702.39a: an attack trigger that may make one target creature of the
/// defending player block this creature this combat, and untap it.
fn provoke() -> Ability {
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::DefendingPlayerOfSource),
        ]),
        players: Players::All,
    };
    let block = Change::Rule(Box::new(Rule::MustBlockObject(ObjRef::Source)));
    let effects = vec![Effect::May(vec![
        continuous(ObjRef::Target(0), Duration::EndOfCombat, block),
        Effect::Untap(ObjSet::One(ObjRef::Target(0))),
    ])];
    trigger(super::attacks(), vec![target], effects)
}
