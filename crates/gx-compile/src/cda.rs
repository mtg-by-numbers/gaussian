//! `gx-compile::cda`: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts.
//!
//! Resolved continuous effects ([`effect_op`]) and non-CDA static abilities
//! ([`part`], `x.cda == false`) both lower onto [`crate::statics::Op`]
//! through the shared mapping `op_of`. A characteristic-defining part
//! (`x.cda == true`, CR 604.3) lowers through [`part`] when it is a counted
//! size ([`Op::SetPtCount`], CR 604.3a), counted over the battlefield, the
//! ability controller's hand, the graveyards, or the battlefield plus every graveyard
//! ([`crate::count`], CR 107.1a); the other characteristic-defining parts
//! keep their named refusals to size each remaining CDA piece in the census.
//! The colours a card sets for itself never come here: they are its face's
//! colours (`crate::layout`, CR 604.3, 105.2):
//!
//! | Change | Static (`!cda`) | CDA (`cda`) refusal | Layer |
//! |---|---|---|---|
//! | add or set card types | `AddTypes`, `SetTypes` | `engine:cda types` | 4 |
//! | remove card types or supertypes | `RemoveTypes` | `engine:cda types` | 4 |
//! | artifact and enchantment types | `AddSubtypes`, `SetSubtypes`, `RemoveSubtypes` | `engine:cda other types` | 4 |
//! | creature types | `AddSubtypes`, `SetCreatureTypes` | `engine:cda creature types` | 4 |
//! | land types | `AddSubtypes`, `SetSubtypes` | `engine:cda land types` | 4 |
//! | colours | `SetColors`, `AddColors` | `engine:cda colours` | 5 |
//! | base size | `SetPt`, `SetPower`, `SetToughness` | `engine:cda size` (`engine:cda count` for an unencodable counted CDA) | 7b, or 7a |
//! | counted power alone (`SetPowerCount`, a `*/N` card) | refused (`engine:cda count`) | [`Op::SetPowerCount`] | 7a |
//! | counted toughness alone (`SetToughnessCount`, an `N/*` card) | refused (`engine:cda count`) | [`Op::SetToughnessCount`] | 7a |
//! | switch power and toughness | `Switch` | `engine:cda size` | 7d |
//! | the name | `SetName` | `engine:cda name` | 3 |
//! | lose all abilities | `RemoveAll` | `engine:cda abilities` | 6 |
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::statics::{Op, PartRow, Scope};
use crate::toggle;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::filter::{CardType, Colour};
use gx_prog::filter::ALL_CREATURE_TYPES;

/// The bits of a counted size's `arg` ([`crate::count`]): a hand size and the
/// counted permanents' relation. Named here because this module's callers and
/// tests read them beside the size it lowers.
pub use crate::count::{COUNT_HAND, COUNT_PLUS_YARD, COUNT_YARD, REL_OPPONENT, REL_YOU};

fn type_mask(v: &[CardType]) -> u16 {
    v.iter().fold(0, |m, t| m | 1u16 << type_bit(*t))
}

/// Colour mask bit in [`Op::SetColors`] / [`Op::AddColors`] meaning "the colour
/// its source chose as it entered" (CR 105.3, 607.2d, 613.1e), pinned to
/// `gx_view::ce::part::Part::CHOSEN_COLOUR`.
pub const CHOSEN_COLOUR: u8 = 1 << 7;

pub(crate) fn colour_mask(v: &[Colour]) -> u8 {
    v.iter().fold(0, |m, c| m | 1u8 << (*c as u8))
}

/// The layer op of a non-CDA type, colour, size or ability-loss change
/// (CR 613.1d-f, 613.4b), shared by resolved effects ([`effect_op`]) and
/// static abilities ([`part`]).
fn op_of(x: &Cda, st: &Subtypes) -> Result<Op, Refusal> {
    Ok(match &x.change {
        CdaChange::CreatureTypes { mode, set } => {
            let arg = match set {
                Types::Listed(names) => pack(names, st, "engine:effect creature types")?,
                Types::All => ALL_CREATURE_TYPES,
            };
            match mode {
                Mode::Add => Op::AddSubtypes(arg),
                Mode::Set => Op::SetCreatureTypes(arg),
            }
        }
        CdaChange::LandTypes { mode, types } => {
            if *mode == Mode::Set && types.is_empty() {
                return Ok(Op::ClearLandTypes);
            }
            let arg = pack(types, st, "engine:effect land types")?;
            match mode {
                Mode::Add => Op::AddSubtypes(arg),
                Mode::Set => Op::SetSubtypes(arg),
            }
        }
        CdaChange::SetPower(p) => Op::SetPower(*p),
        CdaChange::SetToughness(t) => Op::SetToughness(*t),
        CdaChange::AddTypes(v) => Op::AddTypes(u32::from(type_mask(v))),
        CdaChange::AddSupertypes(v) => {
            Op::AddTypes(v.iter().fold(0u32, |m, s| m | 1u32 << (16 + *s as u8)))
        }
        CdaChange::SetTypes(v) => Op::SetTypes(type_mask(v)),
        // Wrong compile (CR 205.1a): every card type goes, not the named one.
        CdaChange::RemoveTypes(_) if toggle::on("type-removal-takes-all") => Op::SetTypes(0),
        CdaChange::RemoveTypes(v) => Op::RemoveTypes(u32::from(type_mask(v))),
        // Wrong compile (CR 205.4b): the supertype stays.
        CdaChange::RemoveSupertypes(_) if toggle::on("supertype-removal-ignored") => {
            Op::RemoveTypes(0)
        }
        CdaChange::RemoveSupertypes(v) => {
            Op::RemoveTypes(v.iter().fold(0u32, |m, s| m | 1u32 << (16 + *s as u8)))
        }
        // CR 205.1a: the engine replaces the subtypes of the same set only.
        CdaChange::OtherTypes { mode, types } => other_types(*mode, types, st)?,
        // Wrong compile (CR 205.1a): the subtype stays.
        CdaChange::RemoveSubtypes(_) if toggle::on("subtype-removal-ignored") => {
            Op::RemoveSubtypes(0)
        }
        CdaChange::RemoveSubtypes(types) => {
            Op::RemoveSubtypes(pack(types, st, "engine:effect other types")?)
        }
        // Wrong compile (CR 613.4d): nothing is switched.
        CdaChange::SwitchPt if toggle::on("switch-dropped") => Op::ModPt { p: 0, t: 0 },
        CdaChange::SwitchPt => Op::Switch,
        // Wrong compile (CR 612.8): the name stays.
        CdaChange::SetName(_) if toggle::on("name-setting-ignored") => Op::ModPt { p: 0, t: 0 },
        // Wrong compile (CR 612.8, 201.2a): it has no name now.
        CdaChange::SetName(_) if toggle::on("set-name-is-none") => Op::SetName(0),
        // CR 201.4: the id every other reader of that name asks for.
        CdaChange::SetName(n) => Op::SetName(st.resolve_card_name(n).ok_or("engine:set name")?),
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
        CdaChange::AddChosenType | CdaChange::ChosenLandType(Mode::Add) => Op::AddChosenType,
        CdaChange::ChosenLandType(Mode::Set) => Op::SetChosenLand,
        CdaChange::ChosenColor(Mode::Set) => Op::SetColors(CHOSEN_COLOUR),
        CdaChange::ChosenColor(Mode::Add) => Op::AddColors(CHOSEN_COLOUR),
        // CR 205.3m, 608.2d: the type is read from the effect's registers, which
        // only a resolved effect fills (`effects::parts`).
        CdaChange::SetChosenType => return Err("engine:static chosen type set".into()),
        // A counted size is a characteristic-defining ability's alone (CR 604.3a).
        CdaChange::SetBasePtCount(_)
        | CdaChange::SetPowerCount(_)
        | CdaChange::SetToughnessCount(_) => {
            return Err("engine:cda count".into());
        }
    })
}

/// The op of an artifact or enchantment subtype added to an object's own or put
/// in the place of those of the same set (CR 205.1a, 205.1b).
fn other_types(mode: Mode, types: &[String], st: &Subtypes) -> Result<Op, Refusal> {
    if types.is_empty() {
        return Err("engine:empty other types".into());
    }
    let arg = pack(types, st, "engine:effect other types")?;
    Ok(match mode {
        // Wrong compile (CR 205.1b): "in addition to its other types" replaces them.
        Mode::Add if toggle::on("other-kind-add-replaces") => Op::SetSubtypes(arg),
        Mode::Add => Op::AddSubtypes(arg),
        // Wrong compile (CR 205.1a): the old subtypes of the set stay.
        Mode::Set if toggle::on("other-kind-set-adds") => Op::AddSubtypes(arg),
        Mode::Set => Op::SetSubtypes(arg),
    })
}

/// The layer part of a change a resolved effect makes (CR 611.2), `None`
/// for the kinds the lowering does not have yet. A characteristic-defining
/// ability (CR 604.3) is never one: it works in every zone.
pub fn effect_op(x: &Cda, st: &Subtypes) -> Result<Option<Op>, Refusal> {
    if x.cda {
        return Ok(None);
    }
    // CR 607.2d: only a static reads what its source chose as it entered.
    if matches!(x.change, CdaChange::ChosenLandType(_)) {
        return Err("engine:effect chosen land type".into());
    }
    // Wrong compile (CR 613.1e): an added colour of a resolved effect adds none.
    if crate::toggle::on("effect-colour-add-dropped")
        && matches!(
            x.change,
            CdaChange::Colors {
                mode: gx_ir::cda::Mode::Add,
                ..
            }
        )
    {
        return Ok(Some(Op::AddColors(0)));
    }
    op_of(x, st).map(Some)
}

/// The creature types a card's own characteristic-defining ability defines
/// (CR 604.3, 205.3m, 613.1d): every creature type, or a non-empty list added
/// to the printed type line.
pub(crate) enum OwnCreatureTypes<'a> {
    All,
    Added(&'a [String]),
}

/// [`OwnCreatureTypes`] of one static ability; `None` for any other static.
pub(crate) fn own_creature_types(
    s: &gx_ir::statics::StaticAbility,
) -> Option<OwnCreatureTypes<'_>> {
    match (&s.scope, s.changes.as_slice(), &s.cond) {
        (gx_ir::statics::Scope::This, [gx_ir::change::Change::Cda(x)], None) if x.cda => {
            match &x.change {
                CdaChange::CreatureTypes {
                    mode: Mode::Set,
                    set: Types::All,
                } => Some(OwnCreatureTypes::All),
                CdaChange::CreatureTypes {
                    mode: Mode::Add,
                    set: Types::Listed(names),
                } if !names.is_empty() => Some(OwnCreatureTypes::Added(names)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The layer-4 characteristic-defining static row that adds `names` to the
/// source's creature types (CR 604.3, 613.1d, 702.140e).
pub(crate) fn own_creature_types_row(
    names: &[String],
    st: &Subtypes,
) -> Result<crate::statics::StaticRow, Refusal> {
    let arg = pack(names, st, "engine:cda creature types")?;
    let scope = Scope {
        self_only: true,
        ..Scope::default()
    };
    Ok(crate::statics::StaticRow {
        parts: vec![PartRow::plain(Op::AddSubtypes(arg), scope)],
        cda: true,
        ..crate::statics::StaticRow::default()
    })
}

/// The subtype ids a layer-4 part's `arg` holds, 16 bits each.
const PACKED: usize = 4;

/// Subtype ids packed 16 bits each, the layer-4 part's `arg`.
fn pack(names: &[String], st: &Subtypes, too_many: &str) -> Result<u64, Refusal> {
    if names.len() > PACKED {
        return Err(too_many.into());
    }
    names
        .iter()
        .enumerate()
        .try_fold(0u64, |a, (i, n)| Ok(a | u64::from(st.id(n)?) << (16 * i)))
}

/// Compiles a change `x` of a static ability whose scope is `sc` into one
/// part row. Non-CDA changes lower through `op_of`; counted-size CDAs lower
/// through `count_part` (CR 604.3a, 613.4a); other CDAs refuse by the part
/// they would be (see the module's table).
pub fn part(x: &Cda, sc: &Scope, st: &Subtypes) -> Result<PartRow, Refusal> {
    if matches!(
        x.change,
        CdaChange::SetBasePtCount(_)
            | CdaChange::SetPowerCount(_)
            | CdaChange::SetToughnessCount(_)
    ) {
        return count_part(x, sc, st);
    }
    if !x.cda {
        return Ok(PartRow {
            ext: 0,
            op: op_of(x, st)?,
            scope: *sc,
        });
    }
    Err(match x.change {
        CdaChange::AddTypes(_)
        | CdaChange::SetTypes(_)
        | CdaChange::AddSupertypes(_)
        | CdaChange::RemoveTypes(_)
        | CdaChange::RemoveSupertypes(_) => "engine:cda types",
        CdaChange::OtherTypes { .. } | CdaChange::RemoveSubtypes(_) => "engine:cda other types",
        CdaChange::CreatureTypes { .. } => "engine:cda creature types",
        CdaChange::LandTypes { .. } => "engine:cda land types",
        CdaChange::Colors { .. } => "engine:cda colours",
        CdaChange::SetBasePt(..)
        | CdaChange::SetPower(_)
        | CdaChange::SetToughness(_)
        | CdaChange::SwitchPt => "engine:cda size",
        CdaChange::LoseAllAbilities => "engine:cda abilities",
        CdaChange::SetName(_) => "engine:cda name",
        CdaChange::SetChosenType => "engine:static chosen type set",
        CdaChange::SetBasePtCount(_)
        | CdaChange::SetPowerCount(_)
        | CdaChange::SetToughnessCount(_) => "engine:cda count",
        // The release marks it characteristic-defining, but it acts in layer
        // 4 or 5 like any other static (CR 105.3, 607.2d, 613.1d, 613.1e).
        CdaChange::AddChosenType | CdaChange::ChosenLandType(_) => {
            return Ok(PartRow {
                ext: 0,
                op: op_of(x, st)?,
                scope: *sc,
            });
        }
        CdaChange::ChosenColor(m) => {
            return Ok(PartRow {
                ext: 0,
                op: match m {
                    Mode::Set => Op::SetColors(CHOSEN_COLOUR),
                    Mode::Add => Op::AddColors(CHOSEN_COLOUR),
                },
                scope: *sc,
            });
        }
    }
    .into())
}

/// The layer-7a CDA or layer-7b non-CDA part of a counted base size (CR 604.3a, 613.4a-b).
fn count_part(x: &Cda, sc: &Scope, st: &Subtypes) -> Result<PartRow, Refusal> {
    if !sc.self_only {
        return Err("engine:cda count".into());
    }
    let (v, sides, op): (&_, _, fn(u64) -> Op) = match (&x.change, x.cda) {
        (CdaChange::SetBasePtCount(v), true) => (
            v,
            (true, true),
            if toggle::on("cda-size-as-modifier") {
                Op::ModPtCount
            } else {
                Op::SetPtCount
            },
        ),
        (CdaChange::SetPowerCount(v), true) => (
            v,
            (true, false),
            if toggle::on("cda-power-count-sets-toughness") {
                Op::SetPtCount
            } else {
                Op::SetPowerCount
            },
        ),
        (CdaChange::SetToughnessCount(v), true) => (
            v,
            (false, true),
            if toggle::on("cda-toughness-count-sets-power") {
                Op::SetPowerCount
            } else {
                Op::SetToughnessCount
            },
        ),
        (CdaChange::SetBasePtCount(v), false) => (v, (true, true), |a| Op::SetBasePtCount(a, 3)),
        (CdaChange::SetPowerCount(v), false) => (v, (true, false), |a| Op::SetBasePtCount(a, 1)),
        (CdaChange::SetToughnessCount(v), false) => {
            (v, (false, true), |a| Op::SetBasePtCount(a, 2))
        }
        _ => return Err("engine:cda count".into()),
    };
    let packed = crate::count::size_arg_scaled(v, st, sides).or_else(|| {
        (!x.cda)
            .then(|| crate::count::counters_on_source(v, st))
            .flatten()
    });
    match packed {
        Some((arg, ext)) => Ok(PartRow {
            ext,
            op: op(arg),
            scope: *sc,
        }),
        None => Err(crate::count::refusal(v)),
    }
}

/// Layer-4 ordering class (CR 205.1a, 205.3d, 613.1d).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer4Kind {
    CardType,
    Subtype,
    Other,
}

const fn layer4_kind(op: Op) -> Layer4Kind {
    match op {
        Op::AddTypes(_) | Op::SetTypes(_) | Op::RemoveTypes(_) => Layer4Kind::CardType,
        Op::AddSubtypes(_)
        | Op::RemoveSubtypes(_)
        | Op::SetSubtypes(_)
        | Op::SetCreatureTypes(_)
        | Op::ClearLandTypes
        | Op::AddChosenType
        | Op::SetChosenLand
        | Op::AddTypesLinked(_) => Layer4Kind::Subtype,
        Op::ModPt { .. }
        | Op::AddKeywords(_)
        | Op::RemoveKeywords(_)
        | Op::Control
        | Op::MonarchControls
        | Op::Rule(_)
        | Op::SetPt { .. }
        | Op::AddColors(_)
        | Op::SetColors(_)
        | Op::RemoveAll
        | Op::SetPower(_)
        | Op::SetToughness(_)
        | Op::SetPtCount(_)
        | Op::ModPtCount(_)
        | Op::ModPtCountBy { .. }
        | Op::SetPowerCount(_)
        | Op::SetToughnessCount(_)
        | Op::Double
        | Op::Switch
        | Op::SetName(_)
        | Op::Copy { .. }
        | Op::GrantTrigger(_)
        | Op::GrantActivated(_)
        | Op::GrantStatic(_)
        | Op::BanStatic(_)
        | Op::SeatStatic(..)
        | Op::SetBasePtCount(_, _)
        | Op::SetPtLinked(_)
        | Op::GrantActivatedOf(_)
        | Op::GrantKeywordsOf(_)
        | Op::KeywordsFound { .. }
        | Op::RingBearer(_)
        | Op::Suspect(_) => Layer4Kind::Other,
    }
}

/// Stable-orders layer-4 card-type parts before layer-4 subtype parts within
/// one effect or static ability (CR 205.1a, 205.3d, 613.1d), leaving every
/// non-layer-4 part at its original index and preserving relative order within
/// each layer-4 group.
pub(crate) fn order_layer4<T>(parts: &mut [T], op: impl Fn(&T) -> Op) {
    for i in 0..parts.len() {
        if layer4_kind(op(&parts[i])) != Layer4Kind::CardType {
            continue;
        }
        let mut cur = i;
        for j in (0..i).rev() {
            match layer4_kind(op(&parts[j])) {
                Layer4Kind::Subtype => {
                    parts.swap(j, cur);
                    cur = j;
                }
                Layer4Kind::CardType => break,
                Layer4Kind::Other => {}
            }
        }
    }
}
