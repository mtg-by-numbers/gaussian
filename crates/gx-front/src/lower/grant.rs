//! `Change::GrantAbility` (CR 613.1f, 113.10): a static that gives its
//! objects an activated or a triggered ability, `"<objects> have '<ability>'"`.
//!
//! The granted ability lowers as any ability of its kind does; the grantee is
//! its source (CR 113.10b), so `Source` in its body names the grantee. Any
//! other payload (a casting permission, a static, a mechanic outside
//! `GRANTABLE`) keeps its refusal by name. `gx-compile` serves a static grant of
//! a triggered ability; any other grant refuses there (`engine:granted ability kind`).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;

/// The mechanics whose granted form is proved: each lowers to a trigger whose
/// look-back (CR 603.10a) or intervening "if" (CR 603.4) reads the grantee, in
/// `scenarios/702/` (persist and undying, evolve, afterlife) or has neither
/// (annihilator, battle cry). Cumulative upkeep, living weapon and
/// soulshift are refused until their own proofs land.
const GRANTABLE: [&str; 6] = [
    "Annihilator",
    "Persist",
    "Undying",
    "Evolve",
    "Afterlife",
    "BattleCry",
];

/// The mechanic's name of `a` (unwrapping `WithPresentation`), if it is one.
fn mechanic_name(mut a: &Value) -> Option<&str> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Mechanic")).then(|| args(a).get("mechanic").and_then(Value::str))?
}

/// The change a `GrantAbility` node's payload `a` lowers to.
pub(super) fn change(a: &Value) -> Result<Change, Refusal> {
    match kind(a) {
        Some("Activated" | "Triggered") => {
            super::ability::ability(a).map(|x: Ability| Change::GrantAbility(Box::new(x)))
        }
        // CR 113.10, 613.1f: a granted keyword mechanic that lowers to a
        // triggered ability is the same ability with the grantee as its
        // source (CR 113.10b). Only the mechanics in `GRANTABLE` are served;
        // any other is refused by name (`shape:granted <mechanic>`).
        Some("Mechanic" | "WithPresentation") => match super::mech::ability(a) {
            Some(Ok(
                ab @ (Ability::Triggered { .. } | Ability::Keyword(Keyword::Annihilator(_))),
            )) => match mechanic_name(a) {
                Some(n) if GRANTABLE.contains(&n) => Ok(Change::GrantAbility(Box::new(
                    if crate::toggle::on("granted-mechanic-body-dropped") {
                        // The wrong compile: the trigger fires and does nothing.
                        match ab {
                            Ability::Triggered { event, .. } => Ability::Triggered {
                                event,
                                body: Default::default(),
                            },
                            other => other,
                        }
                    } else {
                        ab
                    },
                ))),
                n => Err(format!("shape:granted {}", n.unwrap_or("?"))),
            },
            Some(Err(r)) => Err(r),
            _ => Err("Change::GrantAbility".to_owned()),
        },
        _ => Err("Change::GrantAbility".to_owned()),
    }
}
