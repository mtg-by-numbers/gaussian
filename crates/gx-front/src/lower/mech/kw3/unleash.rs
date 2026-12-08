//! Unleash (CR 702.98a): "You may have this permanent enter with an additional
//! +1/+1 counter on it." plus "This permanent can't block as long as it has a
//! +1/+1 counter on it." A static ability that is a replacement on how the
//! permanent enters (CR 614.1c), so it lowers to the face's own entry with the
//! unleash choice ([`Choose::Unleash`]); the engine asks the choice as it
//! enters and keeps the mark its block check reads (`gx_core::chosen`,
//! `gx_core::control::combat::block`).

use crate::json::Value;
use crate::lower::{Refusal, null};
use gx_ir::ability::Ability;
use gx_ir::enter::{Choose, Entry};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Unleash"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it. An unleash with a cost, a filter or an
/// amount is no printed form (CR 702.98a) and refuses by name.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if name != "Unleash" {
        return None;
    }
    let unit = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    Some(if unit {
        Ok(unleash())
    } else {
        Err(format!("engine:mechanic {name}"))
    })
}

/// CR 702.98a: the entry with the unleash choice.
fn unleash() -> Ability {
    Ability::Enter(Box::new(Entry {
        choose: Some(Choose::Unleash),
        ..Entry::default()
    }))
}
