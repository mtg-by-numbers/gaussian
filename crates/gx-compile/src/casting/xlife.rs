//! `gx-compile::casting::xlife`: an additional cost of a spell that pays an X
//! no mana symbol shows: "pay X life", "discard X cards", "exile X cards from
//! your graveyard" (CR 107.3a, 601.2b, 119.4, 701.9a, 406.2). Mana with helpers ("waterbend {X}", CR 701.67a) is
//! one too ([`gx_prog::spell_legs::HELPED_X`], from `layout::parts::with_helpers`).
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
use gx_prog::spell::Leg;
use gx_prog::spell_legs::{
    BLIGHT_X, DISCARD_X, EXILE_FROM_GRAVEYARD, EXILE_GY_X, LIFE_X, REVEAL_HAND, pays_x,
};

use crate::filter::{Refusal, Subtypes};
use crate::layout::Row;

/// Whether `part` pays the announced X (CR 107.3a).
pub(super) fn is_x(part: &CostPart) -> bool {
    matches!(
        part,
        CostPart::PayLife(gx_ir::value::Value::X) | CostPart::Announced { .. }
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

/// The leg of the part `part` of an additional cost, whose number is no X, if a cast pays one of its kind
/// (`gx-prog::part`); else a refusal, `why` where the part has no name for it. A leg that compares with X is
/// read at the announcement (CR 107.3a, 601.2b).
pub(super) fn at_cast(part: &CostPart, st: &Subtypes, why: &str) -> Result<Leg, Refusal> {
    let l = cast_leg_x(part, st)?;
    if l.part().has(gx_prog::part::flag::CAST) && l.n != 0 {
        Ok(l)
    } else {
        Err(why.into())
    }
}

/// The leg of an additional cost part that pays the announced X: "pay X
/// life", "discard X cards", "exile X cards from your graveyard" or "blight X".
pub(super) fn leg(part: &CostPart, st: &Subtypes) -> Result<Leg, Refusal> {
    let bad = || "engine:additional cost part".to_owned();
    Ok(match part {
        // CR 107.3a, 701.21a: the leg a sacrifice of X is in an ability.
        CostPart::Announced { part: one, .. } if matches!(**one, CostPart::Sacrifice { .. }) => {
            crate::layout::parts::leg(part, st)?
        }
        CostPart::Announced { many, part } => {
            crate::layout::parts::sole(*many)?;
            let l = crate::layout::parts::leg(part, st)?;
            let kind = match (&**part, l.kind) {
                (CostPart::Blight(1), _) => BLIGHT_X,
                (CostPart::Discard { random: false, .. }, _) => DISCARD_X,
                (
                    CostPart::Move {
                        to: Destination::Exile,
                        ..
                    },
                    EXILE_FROM_GRAVEYARD,
                ) => EXILE_GY_X,
                _ => return Err(bad()),
            };
            Leg { kind, n: 0, ..l }
        }
        CostPart::PayLife(gx_ir::value::Value::X) => Leg {
            kind: LIFE_X,
            n: 1,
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
    // CR 701.68a: a blight of any X at all is not read.
    let open = |c: &gx_prog::casting::Casting| c.alt.kind == BLIGHT_X && c.alt.n == 0;
    if row.casting.records.iter().any(open) {
        return Err("engine:blight X without a bound".into());
    }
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

/// CR 601.2b, 701.68a: the bound that the text puts on X is that of a [`BLIGHT_X`] leg, whose number says that it has
/// one; no other X has it.
pub(super) fn at_most_toughness(rows: &mut super::Rows) -> Result<(), Refusal> {
    let blight = rows.records.iter_mut().find(|c| c.alt.kind == BLIGHT_X);
    blight.ok_or("engine:bound of the announced X")?.alt.n = 1;
    Ok(())
}
