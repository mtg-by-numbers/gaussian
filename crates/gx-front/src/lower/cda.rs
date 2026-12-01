//! `gx-front::lower::cda`: the cda lowering family: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b, 702.73a).
//!
//! [`change`] is asked for a `Change` no other arm takes, from a static
//! ability and from a continuous effect a resolution makes. It lowers
//! `AddCardType`, `SetCardTypes` and `ReplaceCardTypes` (layer 4), `CreatureTypes` (layer 4,
//! `Set` or `Add`, a listed set or all types), `Colors` (layer 5),
//! `SetBasePowerToughness` and `SetPower` and `SetToughness` of constants
//! (layer 7b), and `RemoveAllAbilities` (layer 6) to a [`Cda`] with `cda`
//! false. The change of a characteristic-defining static
//! (`StaticKind::CharacteristicDefining`, CR 604.3) and `Keyword::Changeling`
//! (702.73a) are asked for by other seams, not this hook: see the handoff.
//!
//! Refused by name: a size that is not a constant (`shape:variable cda`: it
//! needs a value part), a colour or card type the tables lack (`CardType::*`),
//! a colour list of another shape (`shape:colours`) and a creature-type set
//! of another shape (`shape:creature types`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{card_type, colour};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::Change;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Change::SetBasePowerToughness",
    "Change::AddCardType",
    "Change::SetCardTypes",
    "Change::ReplaceCardTypes",
    "Change::CreatureTypes",
    "Change::Colors",
    "Change::SetPower",
    "Change::SetToughness",
    "Change::RemoveAllAbilities",
    "ChangeMode::Set",
    "ChangeMode::Add",
    "CreatureTypeSet::Listed",
    "CreatureTypeSet::All",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "cda/2";

fn variable() -> Refusal {
    shape("variable cda")
}

/// A constant size, or the refusal `shape:variable cda`.
fn constant(v: &Value) -> Result<i16, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .ok_or_else(variable),
        _ => Err(variable()),
    }
}

fn mode(v: &Value) -> Result<Mode, Refusal> {
    match v.str() {
        Some("Set") => Ok(Mode::Set),
        Some("Add") => Ok(Mode::Add),
        other => Err(format!("ChangeMode::{}", other.unwrap_or("?"))),
    }
}

fn strings(v: &Value) -> Option<Vec<&str>> {
    v.arr()?.iter().map(Value::str).collect()
}

/// The creature types of one `CreatureTypes` change.
fn types(v: &Value) -> Result<Types, Refusal> {
    if v.str() == Some("All") {
        return Ok(Types::All);
    }
    match v.get("Listed").and_then(strings) {
        Some(names) => Ok(Types::Listed(
            names.into_iter().map(str::to_owned).collect(),
        )),
        None => Err(shape("creature types")),
    }
}

/// The colours of one `Colors` change.
fn colours(v: &Value) -> Result<Vec<gx_ir::filter::Colour>, Refusal> {
    let names = strings(v).ok_or_else(|| shape("colours"))?;
    names
        .into_iter()
        .map(|n| colour(n).ok_or_else(|| shape("colours")))
        .collect()
}

fn lower(c: &Value) -> Option<Result<CdaChange, Refusal>> {
    let a = args(c);
    let get = |k| a.get(k).unwrap_or(&Value::Null);
    Some(match kind(c)? {
        "AddCardType" => card_type(a.str().unwrap_or("?")).map(|t| CdaChange::AddTypes(vec![t])),
        "SetCardTypes" | "ReplaceCardTypes" => strings(a)
            .ok_or_else(|| shape("card types"))
            .and_then(|v| v.into_iter().map(card_type).collect())
            .map(CdaChange::SetTypes),
        "CreatureTypes" => mode(get("mode")).and_then(|mode| {
            Ok(CdaChange::CreatureTypes {
                mode,
                set: types(get("types"))?,
            })
        }),
        "Colors" => mode(get("mode")).and_then(|mode| {
            Ok(CdaChange::Colors {
                mode,
                colours: colours(get("colors"))?,
            })
        }),
        "SetBasePowerToughness" => constant(get("power"))
            .and_then(|p| Ok(CdaChange::SetBasePt(p, constant(get("toughness"))?))),
        "SetPower" => constant(a).map(CdaChange::SetPower),
        "SetToughness" => constant(a).map(CdaChange::SetToughness),
        "RemoveAllAbilities" => Ok(CdaChange::LoseAllAbilities),
        _ => return None,
    })
}

/// The change a static's `Change` `c` that no other arm takes lowers to, or `None` for today's `Change::` refusal (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    Some(lower(c)?.map(|change| Change::Cda(Box::new(Cda { change, cda: false }))))
}
