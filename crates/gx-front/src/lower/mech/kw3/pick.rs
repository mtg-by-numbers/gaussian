//! Devour, amplify and tribute (CR 702.82a, 702.38a, 702.104a): a static
//! ability that is a replacement on how the permanent enters (CR 614.1c), so
//! each lowers to the face's own entry with its choice ([`Choose::Devour`],
//! [`Choose::Amplify`], [`Choose::Tribute`]); the engine asks it as it enters,
//! before the permanent is on the battlefield (CR 614.12a), and the counters
//! follow from the answer. Devour [quality] (CR 702.82c) and an amount that is
//! not a positive constant refuse `engine:mechanic <name>`.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use gx_ir::ability::Ability;
use gx_ir::enter::{Choose, Entry};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 3] = ["Devour", "Amplify", "Tribute"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v > 0);
    // CR 702.82a: plain devour sacrifices creatures; CR 702.82c: another
    // quality is a variant this does not lower. Amplify and tribute name no filter.
    let filter = x.get("filter");
    let creature =
        filter.is_some_and(|f| kind(f) == Some("CardType") && args(f).str() == Some("Creature"));
    let shaped = null(x.get("cost"))
        && if name == "Devour" {
            creature
        } else {
            null(filter)
        };
    Some(match n.filter(|_| shaped) {
        Some(n) => Ok(entry(name, n)),
        None => Err(format!("engine:mechanic {name}")),
    })
}

/// The entry with the choice of `name` for `n` counters.
fn entry(name: &str, n: u8) -> Ability {
    let choose = match name {
        "Devour" => Choose::Devour(n),
        "Amplify" => Choose::Amplify(n),
        _ => Choose::Tribute(n),
    };
    Ability::Enter(Box::new(Entry {
        choose: Some(choose),
        ..Entry::default()
    }))
}
