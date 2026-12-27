//! `gx-front::lower::counter::heard`: a trigger on counters being put on an object (CR 603.2, 122.6)
//! or removed from one, by a player when it names one.
//!
//! | Event | Lowered as |
//! |---|---|
//! | `Counters { change: Put }` | [`TriggerEvent::EachCounterPut`]: each counter is an occurrence (CR 603.2c) |
//! | the same in a batch per subject, "one or more" | [`TriggerEvent::CountersPut`]: one placement is |
//! | `Counters { change: Removed }`, alone or in the batch | [`TriggerEvent::CountersRemoved`] |
//! | `NthCounter { nth: Constant N }` | [`TriggerEvent::NthCounterPut`] |

use super::field;
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind as node_kind, null, shape};
use gx_ir::ability::TriggerEvent;

/// The event `Counters` with arguments `a`; each counter is an occurrence of its own when `each`.
pub(in crate::lower) fn event(a: &Value, each: bool) -> Result<TriggerEvent, Refusal> {
    let by = match a.get("by") {
        Some(p) if !p.is_null() => Some(player_set(p)?),
        _ => None,
    };
    let objects = filter(field(a, "objects"))?;
    let k = field(a, "kind");
    match field(a, "change").str() {
        Some("Put") => {
            let counter = (!k.is_null()).then(|| super::object_kind(k)).transpose()?;
            Ok(match counter {
                Some(counter) if each => TriggerEvent::EachCounterPut {
                    objects,
                    counter,
                    by,
                },
                None if each => return Err(shape("each counter of any kind")),
                counter => TriggerEvent::CountersPut {
                    objects,
                    counter,
                    by,
                },
            })
        }
        Some("Removed") => Ok(TriggerEvent::CountersRemoved {
            objects,
            counter: (!k.is_null()).then(|| super::object_kind(k)).transpose()?,
            by,
            each,
        }),
        other => Err(format!("CounterChange::{}", other.unwrap_or("?"))),
    }
}

/// The arguments of the counters event a batch per subject wraps: the engine has one event for
/// each object that gets counters (CR 603.2c), so the batch is that event. `None` for a batch
/// of anything else, or one that counts its members.
pub(in crate::lower) fn batched(a: &Value) -> Option<&Value> {
    let subject = field(a, "per").str() == Some("Subject");
    let plain = null(a.get("count")) && null(a.get("including"));
    field(a, "event")
        .get("Counters")
        .filter(|_| subject && plain)
}

/// The event `NthCounter` with arguments `a` (CR 122.7).
pub(in crate::lower) fn nth(a: &Value) -> Result<TriggerEvent, Refusal> {
    let n = field(a, "nth");
    let nth = (node_kind(n) == Some("Constant"))
        .then(|| args(n).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| shape("nth counter number"))?;
    Ok(TriggerEvent::NthCounterPut {
        objects: filter(field(a, "objects"))?,
        counter: super::object_kind(field(a, "kind"))?,
        nth,
    })
}
