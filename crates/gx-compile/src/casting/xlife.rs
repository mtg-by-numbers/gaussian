//! `gx-compile::casting::xlife`: an additional cost of a spell that pays an X
//! no mana symbol shows: "pay X life", "discard X cards", "exile X cards from
//! your graveyard" (CR 107.3a, 601.2b, 119.4, 701.9a, 406.2).
//!
//! The record's leg is [`gx_prog::spell_legs::LIFE_X`], [`DISCARD_X`] or
//! [`EXILE_GY_X`]; the engine announces X with the spell's other choices and
//! pays that much of it. A
//! face with an `{X}` of its own shares the one X, which both bound. The face
//! may hold no hybrid or Phyrexian symbol (their life would share the same
//! total), no X-sized target count and no target whose filter reads X (the
//! announcement would have to leave it a candidate).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;
use gx_prog::casting::flag;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs::{
    DISCARD_X, EXILE_FROM_GRAVEYARD, EXILE_FROM_HAND, EXILE_GY_X, LIFE_X, RETURN_FROM_GRAVEYARD,
    REVEAL_HAND, pays_x,
};

use crate::filter::{Refusal, Subtypes};
use crate::layout::Row;

/// Whether `part` pays the announced X (CR 107.3a).
pub(super) fn is_x(part: &CostPart) -> bool {
    matches!(
        part,
        CostPart::PayLife(gx_ir::value::Value::X)
            | CostPart::DiscardX { .. }
            | CostPart::ExileX { .. }
            | CostPart::SacrificeX { .. }
    )
}

/// Compiles one non-mana casting cost leg (`CostPart::RevealHand`, CR 118.9,
/// 601.2b, 701.16a; or any leg [`crate::layout::parts::leg_x`] builds), whose
/// filter may compare with the announced X (CR 107.3a, 601.2b).
pub(super) fn cast_leg_x(part: &CostPart, st: &Subtypes) -> Result<Leg, Refusal> {
    if matches!(part, CostPart::RevealHand) {
        return Ok(Leg {
            kind: REVEAL_HAND,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    crate::layout::parts::leg_x(part, st)
}

/// Whether `kind` is a non-X required additional casting cost leg the engine pays.
pub(super) fn is_addl_leg(kind: u8) -> bool {
    matches!(
        kind,
        leg::DISCARD
            | leg::SACRIFICE
            | leg::LIFE
            | leg::TAP_UNTAPPED
            | leg::MOVE
            | leg::MOVE_EXILE
            | EXILE_FROM_HAND
            | EXILE_FROM_GRAVEYARD
            | RETURN_FROM_GRAVEYARD
            | REVEAL_HAND
    )
}

/// The leg of an additional cost part that pays the announced X: "pay X
/// life", "discard X cards" or "exile X cards from your graveyard".
pub(super) fn leg(part: &CostPart, st: &Subtypes) -> Result<Leg, Refusal> {
    let bad = || "engine:additional cost part".to_owned();
    Ok(match part {
        CostPart::DiscardX { filter } => {
            // Reads the filter as a one-card discard does.
            let one = CostPart::Discard {
                count: 1,
                filter: filter.clone(),
                random: false,
            };
            Leg {
                kind: DISCARD_X,
                n: 0,
                ..crate::layout::parts::leg(&one, st)?
            }
        }
        CostPart::ExileX { set } => {
            let one = CostPart::Move {
                set: set.clone(),
                count: 1,
                to: Destination::Exile,
            };
            let l = crate::layout::parts::leg(&one, st)?;
            if l.kind != EXILE_FROM_GRAVEYARD {
                return Err(bad());
            }
            Leg {
                kind: EXILE_GY_X,
                n: 0,
                ..l
            }
        }
        // CR 107.3a, 701.21a: the leg a sacrifice of X is in an ability.
        CostPart::SacrificeX { .. } => crate::layout::parts::leg(part, st)?,
        CostPart::PayLife(gx_ir::value::Value::X) => Leg {
            kind: LIFE_X,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        },
        _ => return Err(bad()),
    })
}

/// Whether `row` pays an X no mana symbol shows as an additional cost,
/// refusing a face that mixes it with a target that reads X or a hybrid or
/// Phyrexian symbol. A face with its own `{X}` shares the one announced X,
/// which both bound.
pub(crate) fn of_row(row: &Row) -> Result<bool, Refusal> {
    let has = row
        .casting
        .records
        .iter()
        .any(|c| c.flags & flag::ADDITIONAL != 0 && pays_x(c.alt.kind));
    if has && (!row.flex.is_empty() || row.targets.iter().any(|t| t.filter.reads_x())) {
        return Err("engine:additional cost X with another X".into());
    }
    Ok(has)
}

/// Refuses an X-reading leg outside an alternative or required additional cost,
/// and refuses an alternative cost whose leg reads X beside modes, flex pips,
/// an X target count or an X-reading target (CR 107.3a, 118.9, 601.2b).
pub(super) fn check_alt(row: &Row) -> Result<(), Refusal> {
    let recs = &row.casting.records;
    if recs
        .iter()
        .any(|c| c.alt.filter.reads_x() && !c.alternative() && c.flags & flag::ADDITIONAL == 0)
    {
        return Err(crate::filter::NUMBER.into());
    }
    let has = recs
        .iter()
        .any(|c| c.alternative() && c.alt.filter.reads_x());
    if has
        && (row.modes > 0
            || !row.flex.is_empty()
            || row.counts != 0
            || row.targets.iter().any(|t| t.filter.reads_x()))
    {
        return Err(crate::filter::NUMBER.into());
    }
    Ok(())
}
