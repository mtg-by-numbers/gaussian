//! Riot (CR 702.136a): "You may have this permanent enter with an additional
//! +1/+1 counter on it. If you don't, it gains haste." A static ability that
//! is a replacement on how the permanent enters (CR 614.1c), so it lowers to
//! the face's own entry with the riot choice ([`Choose::Riot`]); the engine
//! asks the choice as it enters and grants the haste (`gx_core::chosen`,
//! `gx_view::ce::riot`). The wrong compile behind `gx_front::toggle` (for the
//! scenario mutants, `cr_compile_kw2b`) drops the choice and always adds the
//! counter.

use crate::json::Value;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::effect::Counter;
use gx_ir::enter::{Choose, Entry};
use gx_ir::value::Value as Num;

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it. A riot with a cost, a filter or an
/// amount is no printed form (CR 702.136a) and refuses by name.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != "Riot" {
        return None;
    }
    let unit = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    Some(if unit {
        Ok(riot())
    } else {
        Err(format!("engine:mechanic {name}"))
    })
}

/// CR 702.136a: the entry with the riot choice.
fn riot() -> Ability {
    let entry = if toggle::on("riot-entry-empty") {
        // Scoped wrong lowering (CR 702.136): riot adds no entry choice.
        Entry::default()
    } else if toggle::on("riot-always-counter") {
        Entry {
            counters: vec![(Counter::PlusOne, Num::Fixed(1))],
            ..Entry::default()
        }
    } else {
        Entry {
            choose: Some(Choose::Riot),
            ..Entry::default()
        }
    };
    Ability::Enter(Box::new(entry))
}
