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
use gx_ir::cost::Cost;
use gx_ir::filter::Filter;
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs::EXILE_FROM_GRAVEYARD;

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
    let (pips, alt) = pay(cost, st)?;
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
        alt,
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

/// The splice cost as its mana and its one non-mana leg (CR 702.47a, 601.2h):
/// a tap of untapped permanents, a sacrifice, a return to hand, or an exile of
/// cards from the caster's graveyard; any other part refuses.
fn pay(cost: &Cost, st: &Subtypes) -> Result<(gx_prog::spell::Pips, Leg), Refusal> {
    let bad = || Refusal::from("engine:splice cost");
    let r = crate::casting::alternative(cost, st).map_err(|_| bad())?;
    let ok = matches!(
        r.alt.kind,
        0 | leg::TAP_UNTAPPED | leg::SACRIFICE | leg::MOVE | EXILE_FROM_GRAVEYARD
    ) && (r.alt.kind == 0 || r.alt.n > 0)
        && (r.alt.kind != 0 || r.pips != [0; 8])
        && r.x == 0
        && r.symbols.all().is_empty();
    if !ok {
        return Err(bad());
    }
    // The wrong compiles (points `splice-tap-leg-skipped` and its three
    // siblings): the leg is dropped, so the card splices for its mana alone.
    let name = match r.alt.kind {
        leg::TAP_UNTAPPED => "splice-tap-leg-skipped",
        leg::SACRIFICE => "splice-sacrifice-leg-skipped",
        leg::MOVE => "splice-return-leg-skipped",
        _ => "splice-exile-leg-skipped",
    };
    let alt = if crate::toggle::on(name) {
        prog::Casting::NONE.alt
    } else {
        r.alt
    };
    Ok((r.pips, alt))
}
