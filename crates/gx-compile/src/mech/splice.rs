//! `gx-compile::mech::splice`: splice onto a quality (CR 702.47a, 612.10) as
//! the one casting record the cast path reads (`gx_core::control::cast::splice`).
//!
//! `Keyword::Splice { onto, cost }` becomes one [`prog::Casting`] with
//! [`flag::SPLICE`]: [`prog::Casting::subtype`] holds the spell subtype the card
//! may be spliced onto, or [`prog::Casting::per_types`] the card-type bits
//! ("instant or sorcery"); [`prog::Casting::pips`] holds the splice mana cost.
//! The card's own spell is its routine, so the appended text needs no further
//! row. Every casting reader ignores a splice record as a way to cast its card.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#splice-cr-70247-61210).
//!
//! Refused: `engine:splice quality` (any quality but one subtype or card types),
//! `engine:splice cost` (a cost that is not plain mana), `engine:splice twice`
//! (a second splice on one face).

use crate::casting::MAX_PER_FACE;
use crate::filter::{Refusal, Subtypes};
use crate::layout::Row;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::Filter;
use gx_prog::casting::{self as prog, flag};

/// Compiles `Keyword::Splice` into `row` (CR 702.47a).
pub(super) fn keyword(
    onto: &Filter,
    cost: &Cost,
    st: &Subtypes,
    row: &mut Row,
) -> Result<(), Refusal> {
    if row.casting.records.iter().any(prog::Casting::splice) {
        return Err("engine:splice twice".into());
    }
    let (per_types, subtype) = quality(onto, st)?;
    let pips = match cost.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 && m.flex.is_empty() => crate::layout::pips(m),
        _ => return Err("engine:splice cost".into()),
    };
    if row.casting.records.len() >= MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    // The wrong compiles: `SpliceNotCompiled` writes no record, so the card is
    // never offered; `SpliceOntoAnySpell` names every card type, so any spell
    // takes it; `SpliceCostDropped` makes the splice free.
    if crate::toggle::on("splice-not-compiled") {
        return Ok(());
    }
    let per_types = if crate::toggle::on("splice-onto-any-spell") {
        u16::MAX
    } else {
        per_types
    };
    let pips = if crate::toggle::on("splice-cost-dropped") {
        [0; 8]
    } else {
        pips
    };
    row.casting.records.push(prog::Casting {
        flags: flag::SPLICE,
        pips,
        per_types,
        subtype: if per_types == 0 { subtype } else { 0 },
        ..Default::default()
    });
    Ok(())
}

/// The quality of a splice: the card-type bits of one or more card types
/// (`AnyOf` of `Type`), or the id of one subtype (CR 702.47a).
fn quality(f: &Filter, st: &Subtypes) -> Result<(u16, u16), Refusal> {
    let bad = || Refusal::from("engine:splice quality");
    match f {
        Filter::Subtype(s) => Ok((0, st.id(s)?)),
        Filter::Type(t) => Ok((1 << crate::filter::type_bit(*t), 0)),
        Filter::AnyOf(fs) if !fs.is_empty() => {
            fs.iter().try_fold((0u16, 0u16), |(m, _), f| match f {
                Filter::Type(t) => Ok((m | 1 << crate::filter::type_bit(*t), 0)),
                _ => Err(bad()),
            })
        }
        _ => Err(bad()),
    }
}
