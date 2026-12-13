//! Fading N (CR 702.32a): one printed ability that is two abilities, so
//! `dedup::push_ability` asks [`abilities`]: the entry counters and the upkeep
//! trigger. Each instance works on its own: entry counters add up and every
//! trigger is its own row. An amount that is not a positive constant, or any
//! cost or filter, refuses `engine:mechanic Fading`. The wrong compiles
//! (`enter_counters`) sit behind `gx_front::toggle`.
//!
//! Ravenous (CR 702.156a) is not here: its draw trigger reads the X its spell
//! was cast with, which only an entry reads today (the compiler refuses X in a
//! trigger). Vanishing (CR 702.63a) is not here either: it needs a trigger on
//! the last counter's removal, which the IR has no event for.

use crate::json::Value;
use crate::lower::lanes::m1_l25::counter_id;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The abilities a printed fading ability `a` lowers to, or
/// `None` when `a` is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") {
        return None;
    }
    if x.get("mechanic").and_then(Value::str)? != "Fading" {
        return None;
    }
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0);
    let fade = crate::lower::counter::plain("FadeCounter");
    Some(match (n, fade) {
        (Some(n), Some(fade)) if plain => Ok(fading(n, fade)),
        _ => Err("engine:mechanic Fading".to_owned()),
    })
}

/// The face's own "this permanent" set.
fn me() -> ObjSet {
    ObjSet::One(ObjRef::Source)
}

/// Fading `n` (CR 702.32a): it enters with `n` fade counters, and at the
/// beginning of its controller's upkeep a fade counter comes off; when none
/// can, it is sacrificed.
fn fading(n: i32, fade: Counter) -> Vec<Ability> {
    // Wrong compile: it enters with a single fade counter, whatever N is.
    let n = if toggle::on("fading-enters-one") {
        1
    } else {
        n
    };
    let enter = Ability::Enter(Box::new(Entry {
        counters: vec![(fade, Num::Fixed(n))],
        ..Entry::default()
    }));
    // "If you can't": no counter is left to remove. The wrong compile asks
    // for two, so the permanent is sacrificed as its last counter would go.
    let need = if toggle::on("fading-sacrifices-at-last") {
        2
    } else {
        1
    };
    let can = Cond::Is(
        ObjRef::Source,
        Filter::Counters {
            kind: counter_id(fade),
            cmp: Cmp::Ge,
            value: Num::Fixed(need),
        },
    );
    // Wrong compile: nothing is sacrificed when no counter can be removed.
    let sacrifice = if toggle::on("fading-no-sacrifice") {
        Vec::new()
    } else {
        vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: me(),
            one: false,
        }]
    };
    let upkeep = Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::If {
                cond: can,
                then: vec![Effect::RemoveCounters(me(), fade, Num::Fixed(1))],
                otherwise: sacrifice,
            }],
            ..Default::default()
        },
    };
    vec![enter, upkeep]
}
