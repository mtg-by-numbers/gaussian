//! `gx-front::lower::mana::commander`: the spell filter of a mana rider that names a
//! commander (CR 903.3, 205.3m, 106.6). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::player_set;
use super::super::{args, kind};
use super::field;
use crate::json::Value;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// Whether `f` is the spell filter "shares a creature type with a commander
/// you own": `SharesWithAny` on the creature types alone (CR 205.3m) against
/// `AnyZone` of the objects that are commanders (CR 903.3) owned by the
/// ability's controller. Any other set, property or owner is not it.
pub(super) fn shares_commander_type(f: &Value) -> bool {
    let a = args(f);
    if kind(f) != Some("SharesWithAny")
        || a.get("property").and_then(Value::str) != Some("CreatureTypes")
    {
        return false;
    }
    let set = field(a, "with");
    let Some([x, y]) = (kind(set) == Some("AnyZone"))
        .then(|| args(args(set)).arr())
        .flatten()
        .filter(|_| kind(args(set)) == Some("AllOf"))
    else {
        return false;
    };
    let commander = |v: &Value| kind(v) == Some("State") && args(v).str() == Some("Commander");
    let mine = |v: &Value| {
        kind(v) == Some("OwnedBy")
            && matches!(player_set(args(v)), Ok(PlayerSet::One(PlayerRef::You)))
    };
    (commander(x) && mine(y)) || (commander(y) && mine(x))
}
