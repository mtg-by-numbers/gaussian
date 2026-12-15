//! Vanishing (CR 702.63a, 702.63b): one printed ability that is up to three
//! abilities, so `dedup::push_ability` asks [`abilities`]. Vanishing N is the
//! parser's `VanishingEnters` with an amount: entry counters of the time kind,
//! an upkeep trigger that takes one off while some are there (an intervening
//! "if", CR 603.4), and a trigger on the removal of the last one that
//! sacrifices the permanent. Vanishing with no number (`Vanishing`, which a
//! card pairs with its own way of getting counters) is the last two. Each
//! instance works on its own (702.63c). An amount that is not a positive
//! constant, or any cost or filter, refuses its mechanic. The wrong compiles
//! (`enter_counters`) sit behind `gx_front::toggle`.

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

/// The abilities a printed vanishing ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") {
        return None;
    }
    let name = x.get("mechanic").and_then(Value::str)?;
    if name != "VanishingEnters" && name != "Vanishing" {
        return None;
    }
    let plain = null(x.get("cost")) && null(x.get("filter"));
    let amount = x.get("amount");
    let n = amount
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(match (name, n, plain) {
        ("VanishingEnters", Some(n), true) => Ok(vanishing(Some(n))),
        ("Vanishing", None, true) if null(amount) => Ok(vanishing(None)),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The face's own "this permanent" set.
fn me() -> ObjSet {
    ObjSet::One(ObjRef::Source)
}

/// Vanishing with `n` entry counters, or without a number (CR 702.63a-b).
fn vanishing(n: Option<i32>) -> Vec<Ability> {
    let time = Counter::Time;
    let mut out = Vec::with_capacity(3);
    // Wrong compile: it enters with a single time counter, whatever N is.
    let n = match n {
        Some(_) if toggle::on("vanishing-enters-one") => Some(1),
        n => n,
    };
    if let Some(n) = n {
        out.push(Ability::Enter(Box::new(Entry {
            counters: vec![(time, Num::Fixed(n))],
            ..Entry::default()
        })));
    }
    // The upkeep removal is gated on a time counter being there (an intervening "if").
    let has = Cond::Is(
        ObjRef::Source,
        Filter::Counters {
            kind: counter_id(time),
            cmp: Cmp::Ge,
            value: Num::Fixed(1),
        },
    );
    // Wrong compile: nothing comes off at the upkeep.
    let take = if toggle::on("vanishing-no-removal") {
        Vec::new()
    } else {
        vec![Effect::RemoveCounters(me(), time, Num::Fixed(1))]
    };
    let mut upkeep = vec![Effect::Intervening(has)];
    upkeep.extend(take);
    out.push(Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: upkeep,
            ..Default::default()
        },
    });
    // Wrong compile: nothing is sacrificed when the last counter goes.
    let sacrifice = if toggle::on("vanishing-no-sacrifice") {
        Vec::new()
    } else {
        vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: me(),
            one: false,
        }]
    };
    out.push(Ability::Triggered {
        event: TriggerEvent::LastCounterRemoved {
            objects: Filter::SameObject(ObjRef::Source),
            counter: time,
        },
        body: Body {
            targets: Vec::new(),
            effects: sacrifice,
            ..Default::default()
        },
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mech(name: &str, amount: &str) -> Value {
        let src = format!(
            r#"{{"args":{{"amount":{amount},"cost":null,"filter":null,"mechanic":"{name}"}},"kind":"Mechanic"}}"#
        );
        crate::json::parse(src.as_bytes()).expect("sample parses")
    }

    const THREE: &str = r#"{"args":3,"kind":"Constant"}"#;

    /// CR 702.63a: a numbered vanishing is the entry counters and two triggers.
    #[test]
    fn numbered_vanishing_is_three_abilities() {
        let a = abilities(&mech("VanishingEnters", THREE)).unwrap().unwrap();
        assert_eq!(a.len(), 3);
        let Ability::Enter(e) = &a[0] else {
            panic!("{a:?}")
        };
        assert_eq!(e.counters, vec![(Counter::Time, Num::Fixed(3))]);
        assert!(matches!(
            &a[2],
            Ability::Triggered {
                event: TriggerEvent::LastCounterRemoved { .. },
                ..
            }
        ));
    }

    /// CR 702.63b: vanishing with no number has no entry counters of its own.
    #[test]
    fn bare_vanishing_has_no_entry_counters() {
        let a = abilities(&mech("Vanishing", "null")).unwrap().unwrap();
        assert_eq!(a.len(), 2);
        assert!(a.iter().all(|x| !matches!(x, Ability::Enter(_))));
    }

    /// A number on the bare form, or none on the numbered form, is refused.
    #[test]
    fn a_wrong_amount_is_refused() {
        assert!(abilities(&mech("Vanishing", THREE)).unwrap().is_err());
        assert!(
            abilities(&mech("VanishingEnters", "null"))
                .unwrap()
                .is_err()
        );
        assert!(abilities(&mech("Fading", THREE)).is_none());
    }
}
