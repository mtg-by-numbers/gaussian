//! Keyword mechanics that return a dying creature with a counter (02
//! "Keyword expansion"): undying (CR 702.93a) and persist (CR 702.79a). Each
//! is one dies trigger whose intervening "if" reads the creature's counters
//! as it last existed (`Cond::SubjectCounters`, CR 603.10a, 603.4) and whose
//! effect puts the card it became back under its owner's control with one
//! counter (`Effect::PutWithCounter`, CR 400.7, 110.2a, 122.6). Each
//! wrong-compile branch sits behind `gx_front::toggle` for the scenario
//! mutants (`cr_compile_kw2a`).

use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Cmp;

/// CR 702.93a: undying is "When this permanent is put into a graveyard from
/// the battlefield, if it had no +1/+1 counters on it, return it to the
/// battlefield under its owner's control with a +1/+1 counter on it."
pub(super) fn undying() -> Ability {
    returns(Counter::PlusOne, "undying-ignores-counters")
}

/// CR 702.79a: persist is "When this permanent is put into a graveyard from
/// the battlefield, if it had no -1/-1 counters on it, return it to the
/// battlefield under its owner's control with a -1/-1 counter on it."
pub(super) fn persist() -> Ability {
    returns(Counter::MinusOne, "persist-ignores-counters")
}

/// The dies trigger that returns the card with one `counter` when it had
/// none of that kind as it last existed. The wrong compile drops the
/// intervening "if" (`wrong`); the engine points of `eng_keyword` break the
/// counter read and the counter put.
fn returns(counter: Counter, wrong: &'static str) -> Ability {
    let back = Effect::PutWithCounter {
        set: ObjSet::One(ObjRef::SourceBecame),
        counter,
    };
    let mut effects = Vec::with_capacity(2);
    if !toggle::on(wrong) {
        // The wrong compile (`persist-reads-plus-counters`) tests the other
        // kind: persist's "if it had no -1/-1 counters" read as +1/+1.
        let read = if counter == Counter::MinusOne && toggle::on("persist-reads-plus-counters") {
            Counter::PlusOne
        } else {
            counter
        };
        effects.push(Effect::Intervening(Cond::SubjectCounters(read, Cmp::Eq, 0)));
    }
    effects.push(back);
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}
