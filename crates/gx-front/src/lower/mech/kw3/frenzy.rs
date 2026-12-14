//! Frenzy (CR 702.68a): one triggered ability over parts the engine has. Every
//! instance is its own ability (702.68b). A number that is not a positive
//! constant, or a cost or filter the keyword does not print, refuses
//! `engine:mechanic Frenzy`. The wrong compiles (`cr_keywords_8`) read the
//! number or the moment wrongly.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Frenzy"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("cost")) && null(x.get("filter"));
    Some(match name {
        "Frenzy" if plain => super::amount(x)
            .and_then(|n| i16::try_from(n).ok())
            .map(frenzy)
            .ok_or_else(refused),
        "Frenzy" => Err(refused()),
        _ => return None,
    })
}

/// CR 702.68a: when this attacker is not blocked, it gets +N/+0 until end of
/// turn. A blocked attacker never triggers it.
fn frenzy(n: i16) -> Ability {
    // Wrong compiles: the bonus is on toughness; the trigger is any attack.
    let (power, toughness) = if toggle::on("frenzy-toughness") {
        (0, n)
    } else {
        (n, 0)
    };
    let me = Filter::SameObject(ObjRef::Source);
    let event = if toggle::on("frenzy-on-attack") {
        TriggerEvent::Attacks(me)
    } else {
        TriggerEvent::AttacksUnblocked(me)
    };
    Ability::Triggered {
        event,
        body: Body {
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::EndOfTurn,
                changes: vec![Change::Pump {
                    power: Amount::Fixed(power),
                    toughness: Amount::Fixed(toughness),
                }],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        },
    }
}
