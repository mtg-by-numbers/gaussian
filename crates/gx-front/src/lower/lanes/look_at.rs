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
use crate::lower::filter::{number, player_ref, set};
use crate::lower::{args, field, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::players::ForEach;
use gx_ir::value::Value as Num;

/// Binding used for the per-player loop of `LookAt(LibraryTops(..))` (past every parser loop's).
const TOP_BIND: u8 = 125;

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The one player whose `zone` the plain card set `v` is (any card, no other filter), if the text names
/// them ([`owner_of`]).
fn zone_of(v: &Value, zone: &str) -> Option<PlayerRef> {
    player_ref(owner_of(v, zone)?).ok()
}

/// The words for the one player whose `zone` the plain card set `v` is (any card, no other filter): a
/// player the text names, or a choice of one of a set.
pub(in crate::lower) fn owner_of<'v>(v: &'v Value, zone: &str) -> Option<&'v Value> {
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
    (kind(one) == Some("One")).then(|| args(one))
}

/// `LookAt` as an effect; `None` for any other operation, looker, filter, zone or take, which
/// keep `Operation::LookAt`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "LookAt" || kind(field(a, "player")) != Some("AbilityController") {
        return None;
    }
    let objs = field(a, "objects");
    match kind(objs) {
        Some("Take") => {
            let t = args(objs);
            if field(t, "from").str() != Some("Top") {
                return None;
            }
            let whose = zone_of(field(t, "objects"), "Library")?;
            Some(number(field(t, "count")).map(|n| Effect::LookAtTop {
                by: PlayerRef::You,
                whose,
                n,
            }))
        }
        Some("LibraryTops") => Some(super::super::players::seats(args(objs)).map(|seats| {
            Effect::ForEachPlayer(Box::new(ForEach {
                binding: TOP_BIND,
                seats,
                body: vec![Effect::LookAtTop {
                    by: PlayerRef::You,
                    whose: PlayerRef::Bound(TOP_BIND),
                    n: Num::Fixed(1),
                }],
            }))
        })),
        Some("One") => Some(set(objs).and_then(|s| match s {
            ObjSet::One(ObjRef::Target(_)) => Ok(Effect::LookAtObjects(s)),
            _ => Err("Operation::LookAt".into()),
        })),
        Some("Zone") => {
            if let Some(p) = zone_of(objs, "Hand") {
                return Some(Ok(Effect::LookAtHand(p)));
            }
            let bfield = field(field(args(objs), "scope"), "Shared").str() == Some("Battlefield");
            if !bfield {
                return None;
            }
            Some(set(objs).and_then(|s| match s {
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                } => Ok(Effect::LookAtObjects(s)),
                _ => Err("Operation::LookAt".into()),
            }))
        }
        _ => None,
    }
}
