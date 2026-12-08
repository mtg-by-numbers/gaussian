//! Graft (CR 702.58a): "Graft N" means "This permanent enters with N +1/+1
//! counters on it" and "Whenever another creature enters, if this permanent
//! has a +1/+1 counter on it, you may move a +1/+1 counter from this permanent
//! onto that creature." One printed ability is two: the entry counters
//! (`Ability::Enter`, CR 614.1c, 122.6) and the enters trigger with its
//! intervening "if" (CR 603.4) and optional single-counter move (CR 608.2d,
//! 122.5). Each instance works separately (CR 702.58b): entry counters add up
//! and each trigger is its own row. A graft amount that is not a positive
//! constant refuses `engine:mechanic Graft`.

use crate::json::Value;
use crate::lower::lanes::m1_l25::counter_id;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The abilities a printed graft ability `a` lowers to, or `None` when `a` is
/// not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Graft") {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i16::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(match n {
        Some(n) if null(x.get("cost")) && null(x.get("filter")) => Ok(graft(n)),
        _ => Err("engine:mechanic Graft".to_owned()),
    })
}

/// The entry counters and the enters trigger of graft `n` (CR 702.58a).
fn graft(n: i16) -> Vec<Ability> {
    let enter = Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::PlusOne, Num::Fixed(n.into()))],
        ..Entry::default()
    }));
    let has_counter = Effect::Intervening(Cond::Is(
        ObjRef::Source,
        Filter::Counters {
            kind: counter_id(Counter::PlusOne),
            cmp: Cmp::Ge,
            value: Num::Fixed(1),
        },
    ));
    let count = if toggle::on("graft-moves-all") {
        None
    } else {
        Some(Num::Fixed(1))
    };
    let mv = Effect::MoveCounters {
        from: ObjRef::Source,
        to: ObjRef::EventSubject,
        counter: Counter::PlusOne,
        count,
    };
    let action = if toggle::on("graft-not-optional") {
        mv
    } else {
        Effect::May(vec![mv])
    };
    let mut effects = Vec::with_capacity(2);
    if !toggle::on("graft-no-intervening-if") {
        effects.push(has_counter);
    }
    effects.push(action);
    let enters = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            ]),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    };
    vec![enter, enters]
}
