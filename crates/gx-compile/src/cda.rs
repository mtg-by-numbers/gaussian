//! `gx-compile::cda`: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts.
//!
//! The walk has a part for each change (`gx-view` `ce::part::Op`: `AddTypes`,
//! `SetTypes`, `AddSubtypes`, `SetSubtypes`, `AddColors`, `SetColors`,
//! `RemoveAll`, `SetPt`), but this crate's [`crate::statics::Op`] has none
//! and [`part`] has no subtype table, so every change refuses, by the part
//! it would be, to size each missing piece in the census:
//!
//! | Change | Refusal | Layer it lowers to |
//! |---|---|---|
//! | add or set card types | `engine:cda types` | 4 |
//! | creature types | `engine:cda creature types` | 4 (needs the subtype table) |
//! | colours | `engine:cda colours` | 5 |
//! | base size | `engine:cda size` | 7b, or 7a for a CDA (CR 613.4a, 613.4b) |
//! | lose all abilities | `engine:cda abilities` | 6 |
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::statics::{Op, PartRow, Scope};
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::filter::{CardType, Colour};
use gx_prog::filter::ALL_CREATURE_TYPES;

fn type_mask(v: &[CardType]) -> u16 {
    v.iter().fold(0, |m, t| m | 1u16 << type_bit(*t))
}

fn colour_mask(v: &[Colour]) -> u8 {
    v.iter().fold(0, |m, c| m | 1u8 << (*c as u8))
}

/// The layer part of a change a resolved effect makes (CR 611.2), `None`
/// for the kinds the lowering does not have yet. A characteristic-defining
/// ability (CR 604.3) is never one: it works in every zone.
pub fn effect_op(x: &Cda, st: &Subtypes) -> Result<Option<Op>, Refusal> {
    if x.cda {
        return Ok(None);
    }
    Ok(Some(match &x.change {
        CdaChange::CreatureTypes { mode, set } => {
            let arg = match set {
                Types::Listed(names) => pack(names, st)?,
                Types::All => ALL_CREATURE_TYPES,
            };
            match mode {
                Mode::Add => Op::AddSubtypes(arg),
                Mode::Set => Op::SetCreatureTypes(arg),
            }
        }
        CdaChange::SetPower(p) => Op::SetPower(*p),
        CdaChange::SetToughness(t) => Op::SetToughness(*t),
        CdaChange::AddTypes(v) => Op::AddTypes(type_mask(v)),
        CdaChange::SetTypes(v) => Op::SetTypes(type_mask(v)),
        CdaChange::Colors {
            mode: Mode::Set,
            colours,
        } => Op::SetColors(colour_mask(colours)),
        CdaChange::Colors {
            mode: Mode::Add,
            colours,
        } => Op::AddColors(colour_mask(colours)),
        CdaChange::SetBasePt(p, t) => Op::SetPt { p: *p, t: *t },
        CdaChange::LoseAllAbilities => Op::RemoveAll,
    }))
}

/// Subtype ids packed 16 bits each, the layer-4 part's `arg` (the cells
/// hold four).
fn pack(names: &[String], st: &Subtypes) -> Result<u64, Refusal> {
    if names.len() > gx_prog::filter::SUBTYPE_CELLS {
        return Err("engine:effect creature types".into());
    }
    names
        .iter()
        .enumerate()
        .try_fold(0u64, |a, (i, n)| Ok(a | u64::from(st.id(n)?) << (16 * i)))
}

/// Compiles a change `x` of a static or an effect whose scope is `sc` into
/// one part row; refused by the part it would be (see the module's table).
pub fn part(x: &Cda, sc: &Scope) -> Result<PartRow, Refusal> {
    let _ = sc;
    Err(match x.change {
        CdaChange::AddTypes(_) | CdaChange::SetTypes(_) => "engine:cda types",
        CdaChange::CreatureTypes { .. } => "engine:cda creature types",
        CdaChange::Colors { .. } => "engine:cda colours",
        CdaChange::SetBasePt(..) | CdaChange::SetPower(_) | CdaChange::SetToughness(_) => {
            "engine:cda size"
        }
        CdaChange::LoseAllAbilities => "engine:cda abilities",
    }
    .into())
}
