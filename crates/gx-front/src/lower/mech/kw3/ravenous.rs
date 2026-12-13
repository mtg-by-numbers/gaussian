//! Ravenous (CR 702.156a): one printed ability that is two abilities, so
//! `dedup::push_ability` asks [`abilities`]: the entry counters (as many +1/+1
//! counters as the X its spell was cast with, CR 107.3m) and an enters trigger
//! with the intervening "if" that X is five or more (CR 603.4), which draws a
//! card. The trigger's X is the source's own cast X
//! (`gx-compile::layout::manatrig` lets it through for this event only). A
//! ravenous ability that carries an amount, a cost or a filter refuses
//! `engine:mechanic Ravenous`. The wrong compiles (`ravenous`) sit behind
//! `gx_front::toggle`.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The abilities a printed ravenous ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Ravenous") {
        return None;
    }
    let plain = null(x.get("amount")) && null(x.get("cost")) && null(x.get("filter"));
    Some(if plain {
        Ok(ravenous())
    } else {
        Err("engine:mechanic Ravenous".to_owned())
    })
}

/// The entry counters and the enters trigger of ravenous (CR 702.156a).
fn ravenous() -> Vec<Ability> {
    // Wrong compile: the counters are fixed at one, whatever X was.
    let amount = if toggle::on("ravenous-one-counter") {
        Num::Fixed(1)
    } else {
        Num::X
    };
    let enter = Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::PlusOne, amount)],
        ..Entry::default()
    }));
    // Wrong compile: the bound is four, so X = 4 draws.
    let bound = if toggle::on("ravenous-bound-four") {
        4
    } else {
        5
    };
    let big = Effect::Intervening(Cond::Compare(Num::X, Cmp::Ge, Num::Fixed(bound)));
    let mut effects = Vec::with_capacity(2);
    // Wrong compile: the card is drawn whatever X was.
    if !toggle::on("ravenous-no-bound") {
        effects.push(big);
    }
    effects.push(Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)));
    let enters = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    };
    vec![enter, enters]
}
