//! `gx-front::lower::cda::edits`: types taken away, subtypes that are not creature
//! types, and switched power and toughness (CR 205.1a, 205.1b, 205.3g to 205.3i,
//! 205.4b, 613.1d, 613.4d).
//!
//! An added list is all land types, all artifact and enchantment types, or all
//! creature types ([`super::subtypes`]'s); a mixed list, or a name of another set,
//! refuses `shape:mixed subtypes`. Replacing artifact types lowers to
//! `CdaChange::OtherTypes`, which replaces the subtypes of that set and no other.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::strings;
use crate::json::Value;
use crate::lower::filter::{card_type, subtype, supertype};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::cda::{CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::filter::CardType;

/// Land types (CR 205.3i).
const LAND: &[&str] = &[
    "Cave",
    "Desert",
    "Forest",
    "Gate",
    "Island",
    "Lair",
    "Locus",
    "Mine",
    "Mountain",
    "Plains",
    "Planet",
    "Power-Plant",
    "Sphere",
    "Swamp",
    "Tower",
    "Town",
    "Urza's",
];

/// Artifact and enchantment types (CR 205.3g, 205.3h).
const OTHER: &[&str] = &[
    "Attraction",
    "Aura",
    "Background",
    "Blood",
    "Bobblehead",
    "Book",
    "Cartouche",
    "Case",
    "Class",
    "Clue",
    "Communicator",
    "Contraption",
    "Curse",
    "Equipment",
    "Food",
    "Fortification",
    "Gold",
    "Heartwood",
    "Incubator",
    "Infinity",
    "Junk",
    "Lander",
    "Map",
    "Mutagen",
    "Plan",
    "Powerstone",
    "Role",
    "Room",
    "Rune",
    "Saga",
    "Shard",
    "Shrine",
    "Spacecraft",
    "Stone",
    "Treasure",
    "Vehicle",
    "Vibranium",
];

/// The `Subtypes` edit `e` when it is one of this file's: an added list with a
/// subtype that is not a creature type, a removed list, or a replacement of the
/// artifact types. `None` for every edit [`super::subtypes`] takes.
pub(super) fn subtypes(e: &Value) -> Option<Result<CdaChange, Refusal>> {
    if let Some(v) = e.get("Remove") {
        return Some(names(v).map(CdaChange::RemoveSubtypes));
    }
    // CR 205.1a: the subtypes it had go with the card types they were of.
    let of = |kind| e.get("Replace").and_then(|r| r.get(kind));
    if let Some(v) = of("Artifact").or_else(|| of("Enchantment")) {
        return Some(names(v).map(|types| CdaChange::OtherTypes {
            mode: Mode::Set,
            types,
        }));
    }
    let types = names(e.get("Add")?).ok()?;
    let all = |set: &[&str]| types.iter().all(|n| set.contains(&n.as_str()));
    let mode = Mode::Add;
    if all(LAND) {
        return Some(Ok(CdaChange::LandTypes { mode, types }));
    }
    if all(OTHER) {
        return Some(Ok(CdaChange::OtherTypes { mode, types }));
    }
    types
        .iter()
        .any(|n| LAND.contains(&n.as_str()) || OTHER.contains(&n.as_str()))
        .then(|| Err(shape("mixed subtypes")))
}

/// The names of a list of subtypes, none of them empty.
fn names(v: &Value) -> Result<Vec<String>, Refusal> {
    strings(v)
        .filter(|v| !v.is_empty())
        .map(|v| v.into_iter().map(|n| subtype(n).to_owned()).collect())
        .ok_or_else(|| shape("subtype edit"))
}

/// A card type or a supertype taken away (CR 205.1a, 205.4b), or power and
/// toughness switched (CR 613.4d), or the name set (CR 612.8); `None` for every other change.
pub(super) fn change(c: &Value) -> Option<Result<CdaChange, Refusal>> {
    let name = || args(c).str().unwrap_or("?");
    Some(match kind(c)? {
        "RemoveCardType" => card_type(name()).map(|t| CdaChange::RemoveTypes(vec![t])),
        "RemoveSupertype" => supertype(name()).map(|s| CdaChange::RemoveSupertypes(vec![s])),
        "SwitchPowerToughness" => Ok(CdaChange::SwitchPt),
        // CR 612.8: "named N", the text of a type-changing effect that sets the name.
        "SetName" => (args(c).str().filter(|n| !n.is_empty()))
            .map(|n| CdaChange::SetName(n.to_owned()))
            .ok_or_else(|| shape("set name")),
        _ => return None,
    })
}

/// Whether the effect gives a name and the card type artifact alone, as an addition. "Becomes an artifact
/// named N" replaces the card types (CR 205.1a); only "artifact creature", "in addition" and "still"
/// keep them (205.1b), and none of those is in such a text: the data has to say `SetCardTypes`.
pub(in crate::lower) fn adds_for_becomes(changes: &[Change]) -> bool {
    let has = |f: &dyn Fn(&CdaChange) -> bool| {
        (changes.iter()).any(|c| matches!(c, Change::Cda(x) if f(&x.change)))
    };
    let adds = |t| has(&|c| matches!(c, CdaChange::AddTypes(v) if v.contains(&t)));
    has(&|c| matches!(c, CdaChange::SetName(_)))
        && adds(CardType::Artifact)
        && !adds(CardType::Creature)
}
