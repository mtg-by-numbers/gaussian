//! `gx-front::lower::look_at`: the controller looks at the top cards of a library or at a hand
//! (CR 701.20e, 401.2, 402.3).
//!
//! | `LookAt` | Lowers to |
//! |---|---|
//! | `player: AbilityController`, `objects: Take(n, Top, a player's library)` | `Effect::LookAtTop { whose, n }` |
//! | `player: AbilityController`, `objects:` every card of a player's hand | `Effect::LookAtHand(whose)` |
//!
//! Any other looker, filter, zone or take keeps `Operation::LookAt`. A look moves nothing and
//! changes no order; only the looker learns the cards.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{number, player_ref};
use crate::lower::{args, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// The parser kinds this lane lowers everywhere they appear: none (`exempt`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether every `LookAt` of `v` is a shape [`effect`] lowers, and one is there.
fn only_ours(v: &Value, seen: &mut bool) -> bool {
    match v {
        Value::Obj(m) => {
            if kind(v) == Some("LookAt") {
                *seen = true;
                return effect("LookAt", args(v)).is_some();
            }
            m.iter().all(|(_, x)| only_ours(x, seen))
        }
        Value::Arr(xs) => xs.iter().all(|x| only_ours(x, seen)),
        _ => true,
    }
}

fn exempt(a: &Value, k: &str) -> bool {
    let mut seen = false;
    k == "Operation::LookAt" && only_ours(a, &mut seen) && seen
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The one player whose `zone` the plain card set `v` is (any card, no other filter).
fn zone_of(v: &Value, zone: &str) -> Option<PlayerRef> {
    let a = (kind(v) == Some("Zone")).then(|| args(v))?;
    if !matches!(field(a, "kind").str(), Some("Card" | "Any"))
        || kind(field(a, "filter")) != Some("Any")
    {
        return None;
    }
    let p = field(a, "scope")
        .get("Players")
        .filter(|p| field(p, "zone").str() == Some(zone))?;
    let one = field(p, "players");
    (kind(one) == Some("One")).then(|| player_ref(args(one)).ok())?
}

/// `LookAt` as an effect; `None` for any other operation, looker, filter, zone or take, which
/// keep `Operation::LookAt`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "LookAt" || kind(field(a, "player")) != Some("AbilityController") {
        return None;
    }
    let objs = field(a, "objects");
    if kind(objs) != Some("Take") {
        return zone_of(objs, "Hand").map(|p| Ok(Effect::LookAtHand(p)));
    }
    let t = args(objs);
    if field(t, "from").str() != Some("Top") {
        return None;
    }
    let whose = zone_of(field(t, "objects"), "Library")?;
    Some(number(field(t, "count")).map(|n| Effect::LookAtTop { whose, n }))
}
