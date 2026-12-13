//! Modular (CR 702.43a): "Modular N" means "This permanent enters with N
//! +1/+1 counters on it" and "When this permanent is put into a graveyard
//! from the battlefield, you may put a +1/+1 counter on target artifact
//! creature for each +1/+1 counter on this permanent." One printed ability
//! is two: the entry counters (`Ability::Enter`, CR 614.1c, 122.6) and the
//! dies trigger, whose amount is the count the creature had as it last
//! existed (`Expr::SubjectCountersLki`, CR 603.10a), kept when it died, since
//! the card in the graveyard is a new object with none (CR 400.7). Each
//! instance is its own pair (702.43b). A modular amount that is not a
//! positive constant ("modular—sunburst") refuses `engine:mechanic Modular`.
//! The wrong compile (`cr_compile_kw2b`) puts the counters without asking.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect, Target, TargetKind};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::value::Value as Num;

/// The abilities a printed modular ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Modular") {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i16::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(match n {
        Some(n) if null(x.get("cost")) && null(x.get("filter")) => Ok(modular(n)),
        _ => Err("engine:mechanic Modular".to_owned()),
    })
}

/// The entry counters and the dies trigger of modular `n` (CR 702.43a).
fn modular(n: i16) -> Vec<Ability> {
    let enter = Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::PlusOne, Num::Fixed(n.into()))],
        ..Entry::default()
    }));
    let put = Effect::AddCounters {
        on: ObjSet::One(ObjRef::Target(0)),
        counter: Counter::PlusOne,
        count: Num::Expr(Box::new(Expr::SubjectCountersLki(Counter::PlusOne))),
    };
    let effect = if toggle::on("modular-not-optional") {
        put
    } else {
        Effect::May(vec![put])
    };
    let dies = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Artifact),
                    Filter::Type(CardType::Creature),
                ]),
                players: Default::default(),
            }],
            effects: vec![effect],
            ..Default::default()
        },
    };
    // Wrong compile (`cr_702_real_a`): the creature enters with no counters.
    if toggle::on("modular-enters-bare") {
        return vec![dies];
    }
    vec![enter, dies]
}
