//! `gx-compile::cda`: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts.
//!
//! Resolved continuous effects lower through [`effect_op`] onto
//! [`crate::statics::Op`]. A characteristic-defining part lowers through
//! [`part`] when it is a counted size ([`Op::SetPtCount`], CR 604.3a); the
//! other characteristic-defining and static parts still refuse, by the part
//! they would be, to size each missing piece in the census:
//!
//! | Change | Refusal | Layer it lowers to |
//! |---|---|---|
//! | add or set card types | `engine:cda types` | 4 |
//! | creature types | `engine:cda creature types` | 4 (needs the subtype table) |
//! | colours | `engine:cda colours` | 5 |
//! | base size | `engine:cda size` (`engine:cda count` for a counted CDA the count cannot encode) | 7b, or 7a |
//! | lose all abilities | `engine:cda abilities` | 6 |
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::statics::{Op, PartRow, Scope};
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::ALL_CREATURE_TYPES;

/// The `arg` bit of a counted size that counts the cards in the ability
/// controller's hand instead of battlefield permanents (`gx_view::ce::part::COUNT_HAND`).
pub const COUNT_HAND: u64 = 1 << 18;

/// The `arg` bits 16..18 of a counted size: the controller relation of the
/// counted permanents (0 any, 1 you, 2 an opponent).
pub const REL_YOU: u64 = 1 << 16;

/// See [`REL_YOU`].
pub const REL_OPPONENT: u64 = 2 << 16;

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
        // A counted size is a characteristic-defining ability's alone (CR 604.3a).
        CdaChange::SetBasePtCount(_) => return Err("engine:cda count".into()),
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
pub fn part(x: &Cda, sc: &Scope, st: &Subtypes) -> Result<PartRow, Refusal> {
    if matches!(x.change, CdaChange::SetBasePtCount(_)) {
        return count_part(x, sc, st);
    }
    Err(match x.change {
        CdaChange::AddTypes(_) | CdaChange::SetTypes(_) => "engine:cda types",
        CdaChange::CreatureTypes { .. } => "engine:cda creature types",
        CdaChange::Colors { .. } => "engine:cda colours",
        CdaChange::SetBasePt(..) | CdaChange::SetPower(_) | CdaChange::SetToughness(_) => {
            "engine:cda size"
        }
        CdaChange::LoseAllAbilities => "engine:cda abilities",
        CdaChange::SetBasePtCount(_) => "engine:cda count",
    }
    .into())
}

/// The layer-7a part of a counted-size CDA (CR 604.3a, 613.4a): `engine:cda
/// count` unless the ability is a characteristic-defining one over its own
/// source and the count is one of the two shapes the walk reads.
fn count_part(x: &Cda, sc: &Scope, st: &Subtypes) -> Result<PartRow, Refusal> {
    let CdaChange::SetBasePtCount(v) = &x.change else {
        return Err("engine:cda count".into());
    };
    match count_arg(v, st) {
        Some(arg) if x.cda && sc.self_only => Ok(PartRow {
            op: Op::SetPtCount(arg),
            scope: *sc,
        }),
        _ => Err("engine:cda count".into()),
    }
}

/// The `arg` of a counted size ([`Op::SetPtCount`]): the card types, the
/// controller relation and the subtype of the permanents a battlefield count
/// reads, or [`COUNT_HAND`] for a count of the ability controller's hand.
/// `None` for a count of any other shape (`engine:cda count`).
fn count_arg(v: &Value, st: &Subtypes) -> Option<u64> {
    let Value::Count(set) = v else {
        return None;
    };
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = &**set
    else {
        return None;
    };
    match zone {
        Zone::Battlefield if players.is_none() => {
            let mut types = 0u16;
            let mut rel = 0u64;
            let mut subtype = 0u16;
            walk(filter, &mut types, &mut rel, &mut subtype, st).ok()?;
            Some(u64::from(types) | rel | (u64::from(subtype) << 32))
        }
        // CR 402.1: the cards in the ability controller's hand.
        Zone::Hand
            if matches!(players, Some(PlayerSet::One(PlayerRef::You)))
                && matches!(filter, Filter::Any | Filter::Card) =>
        {
            Some(COUNT_HAND)
        }
        _ => None,
    }
}

/// Folds one conjunct of a counted battlefield set's filter into the type
/// mask, the controller relation and the subtype id. `Permanent` and `Any`
/// carry no bit; anything else the engine cannot test refuses the count.
fn walk(
    f: &Filter,
    types: &mut u16,
    rel: &mut u64,
    subtype: &mut u16,
    st: &Subtypes,
) -> Result<(), Refusal> {
    const ATOM: &str = "engine:cda count";
    match f {
        Filter::Any | Filter::Permanent => Ok(()),
        Filter::AllOf(v) => v.iter().try_for_each(|x| walk(x, types, rel, subtype, st)),
        Filter::Type(t) => {
            let bit = 1u16 << type_bit(*t);
            if *types != 0 && *types != bit {
                return Err(ATOM.into());
            }
            *types = bit;
            Ok(())
        }
        Filter::Subtype(name) => {
            let id = st.id(name)?;
            if *subtype != 0 && *subtype != id {
                return Err(ATOM.into());
            }
            *subtype = id;
            Ok(())
        }
        Filter::Controller(r) => {
            let code = match r {
                Relation::You => REL_YOU,
                Relation::Opponent => REL_OPPONENT,
            };
            if *rel != 0 && *rel != code {
                return Err(ATOM.into());
            }
            *rel = code;
            Ok(())
        }
        _ => Err(ATOM.into()),
    }
}
