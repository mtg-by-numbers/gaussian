//! Cumulative upkeep (CR 702.24a): "At the beginning of your upkeep, if this
//! permanent is on the battlefield, put an age counter on this permanent.
//! Then you may pay [cost] for each age counter on it. If you don't,
//! sacrifice it." It expands into an upkeep trigger whose intervening "if"
//! (CR 603.4) counts the source on the battlefield, an age counter put on
//! it, one optional payment of the cost times its age counters
//! ([`Effect::PayPerCounter`]) and "sacrifice this" when it was not paid.
//! Only a mana cost lowers; a cost with another part or with a choice per
//! counter (CR 702.24a) refuses `engine:mechanic CumulativeUpkeep`. The
//! wrong compiles (`cr_compile_kw2a`) pay the cost once, put no age counter,
//! or keep the permanent unpaid.

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::{Cmp, Value as Num};

/// The mechanics this module lowers.
pub const MECHANICS: [&str; 1] = ["CumulativeUpkeep"];

/// The lowering of mechanic `name` (`x` is the node's `args`), `None` when
/// this module does not lower it.
pub fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match (mana.as_ref().and_then(mana_only), age()) {
        (Some(m), Some(age)) if plain => Ok(cumulative(m, age)),
        _ => Err(refused()),
    })
}

/// The age counter (CR 122.1, 702.24a): a counter with no rules meaning of
/// its own.
fn age() -> Option<Counter> {
    crate::lower::counter::plain("AgeCounter")
}

/// The cumulative upkeep trigger for mana cost `m` (CR 702.24a, 603.4,
/// 118.12).
fn cumulative(m: ManaCost, age: Counter) -> Ability {
    let me = || ObjSet::One(ObjRef::Source);
    let here = Cond::Compare(
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::SameObject(ObjRef::Source),
        })),
        Cmp::Ge,
        Num::Fixed(1),
    );
    let pay = Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Mana(m)],
        },
    });
    // Mutant: the cost is paid once, not once per age counter.
    let payment = if toggle::on("cumulative-upkeep-pays-once") {
        Effect::Pay(pay)
    } else {
        Effect::PayPerCounter(pay, age)
    };
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: [
                vec![Effect::Intervening(here)],
                aged(me(), age),
                vec![
                    payment,
                    Effect::If {
                        cond: Cond::Not(Box::new(Cond::Paid(0))),
                        then: unpaid(me()),
                        otherwise: Vec::new(),
                    },
                ],
            ]
            .concat(),
            ..Default::default()
        },
    }
}

/// "Put an age counter on this permanent" (CR 702.24a).
fn aged(me: ObjSet, age: Counter) -> Vec<Effect> {
    // Mutant: no age counter is put.
    if toggle::on("cumulative-upkeep-no-age") {
        return Vec::new();
    }
    vec![Effect::AddCounters {
        on: me,
        counter: age,
        count: Num::Fixed(1),
    }]
}

/// "If you don't, sacrifice it" (CR 702.24a).
fn unpaid(me: ObjSet) -> Vec<Effect> {
    // Mutant: the permanent is kept unpaid.
    if toggle::on("cumulative-upkeep-keeps-unpaid") {
        return Vec::new();
    }
    vec![Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: me,
        one: false,
    }]
}
