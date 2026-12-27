//! Cumulative upkeep (CR 702.24a): each upkeep, an age counter, then the cost
//! once per age counter, or the permanent is sacrificed. It expands into an upkeep trigger whose intervening "if"
//! (CR 603.4) counts the source on the battlefield, an age counter put on
//! it, one optional payment of the cost times its age counters
//! ([`Effect::PayPerCounter`]) and "sacrifice this" when it was not paid.
//! A mana cost lowers, a payment of life, and the drawing of cards or counters put
//! on the permanent, each done once as many times over; a cost of several parts or with a
//! choice per counter (CR 702.24a) refuses `engine:mechanic CumulativeUpkeep`. The
//! wrong compiles (`cr_compile_kw2a`) pay the cost once, put no age counter,
//! or keep the permanent unpaid.

use super::super::{Refusal, args, cost, kind, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::{Cmp, Value as Num};

/// The mechanics this module lowers.
pub const MECHANICS: &[&str] = &["CumulativeUpkeep"];

/// The lowering of mechanic `name` (`x` is the node's `args`), `None` when
/// this module does not lower it.
pub fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let Some(age) = age().filter(|_| plain) else {
        return Some(Err(refused()));
    };
    Some(
        x.get("cost")
            .and_then(|c| upkeep(c, age))
            .map(|u| cumulative(u, age))
            .ok_or_else(refused),
    )
}

/// `n` for each age counter on the permanent (CR 702.24a).
fn each(n: i32, age: Counter) -> Num {
    let count = Num::Expr(Box::new(Expr::CountersOn(Some(age), ObjRef::Source)));
    if n == 1 {
        return count;
    }
    Num::Expr(Box::new(Expr::Mul(count, Num::Fixed(n))))
}

/// The payment of cost `c` once per age counter, and the sacrifice when it is not paid (CR
/// 702.24a, 118.12); `None` for a cost this module does not take.
fn upkeep(c: &Value, age: Counter) -> Option<Vec<Effect>> {
    let me = || ObjSet::One(ObjRef::Source);
    // A cost anyone can pay is an act the player may do (CR 118.3, 608.2d).
    let act = |e: Effect| vec![Effect::MayElse(Box::new([vec![e], unpaid(me())]))];
    if let Some([part]) = c.get("parts").and_then(Value::arr)
        && let Some(d) = part.get("Draw")
    {
        let n = d.get("count").filter(|n| kind(n) == Some("Constant"))?;
        let n = i32::try_from(args(n).int()?).ok()?;
        return Some(act(Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            each(n, age),
        )));
    }
    let c = cost(c).ok()?;
    let pay = |e: Effect| {
        vec![
            e,
            Effect::If {
                cond: Cond::Not(Box::new(Cond::Paid(0))),
                then: unpaid(me()),
                otherwise: Vec::new(),
            },
        ]
    };
    Some(match c.parts.as_slice() {
        [CostPart::PayLife(Num::Fixed(n))] => pay(Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::PayLife(each(*n, age))],
            },
        }))),
        [CostPart::PutCountersOnSource { kind, count }] => act(Effect::AddCounters {
            on: me(),
            counter: *kind,
            count: each(i32::from(*count), age),
        }),
        _ => pay(mana(mana_only(&c)?, age)),
    })
}

/// The payment of mana cost `m` once per age counter.
fn mana(m: ManaCost, age: Counter) -> Effect {
    let pay = Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Mana(m)],
        },
    });
    // Mutant: the cost is paid once, not once per age counter.
    if toggle::on("cumulative-upkeep-pays-once") {
        Effect::Pay(pay)
    } else {
        Effect::PayPerCounter(pay, age)
    }
}

/// The age counter (CR 122.1, 702.24a): a counter with no rules meaning of
/// its own.
fn age() -> Option<Counter> {
    crate::lower::counter::plain("AgeCounter")
}

/// The cumulative upkeep trigger whose payment is `upkeep` (CR 702.24a, 603.4,
/// 118.12).
fn cumulative(upkeep: Vec<Effect>, age: Counter) -> Ability {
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
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: [vec![Effect::Intervening(here)], aged(me(), age), upkeep].concat(),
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
