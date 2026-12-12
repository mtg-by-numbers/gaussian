//! `gx-front::lower::lanes::counters_each`: counters on each of some objects, as many as
//! that object's own number (CR 122.1, 608.2c, 608.2f).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `PutCountersEach { objects, kind, up_to: false, amount: ObjectProperty { CurrentOrLastKnown, Affected, P } }` with `P` power, toughness, mana value or colour count | `Effect::AddCountersEach { on, counter, count: P }` | 122.1, 608.2f, 105.2, 202.2 |
//!
//! Any other `up_to` or amount refuses `shape:counters each amount`; the objects and the
//! counter kind keep their own refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, counter, filter, kind, null, shape};
use gx_ir::effect::Effect;
use gx_ir::filter::Prop;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::PutCountersEach"];

/// This lane's hooks: the `PutCountersEach` operation.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The property `v` reads of the affected object itself, as it is or was last.
fn own_property(v: &Value) -> Option<Prop> {
    if kind(v) != Some("ObjectProperty") {
        return None;
    }
    let a = args(v);
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown")
        || kind(a.get("object")?) != Some("Affected")
    {
        return None;
    }
    match a.get("property").and_then(Value::str)? {
        "Power" => Some(Prop::Power),
        "Toughness" => Some(Prop::Toughness),
        "ManaValue" => Some(Prop::ManaValue),
        "ColorCount" => Some(Prop::ColorCount),
        _ => None,
    }
}

fn effect(op: &str, a: &Value) -> Answer<Effect> {
    if op != "PutCountersEach" {
        return None;
    }
    Some((|| {
        let count = own_property(a.get("amount").unwrap_or(&Value::Null));
        let (Some(count), false) = (count, matches!(a.get("up_to"), Some(Value::Bool(true)))) else {
            return Err(shape("counters each amount"));
        };
        if null(a.get("objects")) {
            return Err(shape("counters each objects"));
        }
        Ok(Effect::AddCountersEach {
            on: filter::set(a.get("objects").unwrap_or(&Value::Null))?,
            counter: counter::object_kind(a.get("kind").unwrap_or(&Value::Null))?,
            count,
        })
    })())
}
