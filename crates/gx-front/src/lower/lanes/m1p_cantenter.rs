//! `gx-front::lower::lanes::m1p_cantenter`: the lowering of "cards [in
//! graveyards] can't enter the battlefield" (CR 614.17d, 614.17c). One
//! `CantEnter` ability with a card filter and a `from`: nothing (every zone)
//! or all players' graveyards or libraries. It is [`Repl::CantEnter`]; a
//! `from` of any other zone, one player's zone or a field this reading does
//! not carry answers `None` and keeps the refusal by kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, filter, kind};
use gx_ir::ability::{Ability, Repl};
use gx_ir::filter::Zone;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Ability::CantEnter"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The zone of `from`: `Some(None)` for no zone named, `Some(Some(z))` for
/// every player's graveyard or library, `None` for anything else.
fn from_zone(from: &Value) -> Option<Option<Zone>> {
    if from.is_null() {
        return Some(None);
    }
    let p = from.get("Players")?;
    let players = p.get("players")?;
    if from.obj()?.len() != 1 || p.obj()?.len() != 2 || kind(players) != Some("All") {
        return None;
    }
    match p.get("zone")?.str()? {
        "Graveyard" => Some(Some(Zone::Graveyard)),
        "Library" => Some(Some(Zone::Library)),
        _ => None,
    }
}

fn ability(a: &Value) -> Answer<Ability> {
    if kind(a) != Some("CantEnter") {
        return None;
    }
    let x = args(a);
    if x.obj()?.len() != 2 {
        return None;
    }
    let from = from_zone(x.get("from")?)?;
    Some(
        filter::filter(x.get("cards")?)
            .map(|cards| Ability::Replacement(Repl::CantEnter { cards, from })),
    )
}
