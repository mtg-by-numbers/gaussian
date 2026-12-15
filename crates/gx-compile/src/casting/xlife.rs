//! `gx-compile::casting::xlife`: an additional cost of a spell that pays an X
//! no mana symbol shows, "pay X life" (CR 107.3a,
//! 601.2b, 119.4).
//!
//! The record's leg is [`gx_prog::spell_legs::LIFE_X`]; the
//! engine announces X with the spell's other choices and pays that much life. A
//! face with an `{X}` of its own shares the one X, which both bound. The face
//! may hold no hybrid or Phyrexian symbol (their life would share the same
//! total), no X-sized target count and no target whose filter reads X (the
//! announcement would have to leave it a candidate).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::flag;
use gx_prog::spell::Leg;
use gx_prog::spell_legs::LIFE_X;

use crate::filter::Refusal;
use crate::layout::Row;

/// The leg of a "pay X life" additional cost.
pub(super) fn leg() -> Leg {
    Leg {
        kind: LIFE_X,
        n: 0,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// Whether `row` pays an X no mana symbol shows as an additional cost,
/// refusing a face that mixes it with an X-sized target count, a target that
/// reads X or a hybrid or Phyrexian symbol. A face with its own `{X}` shares
/// the one announced X, which both bound.
pub(crate) fn of_row(row: &Row) -> Result<bool, Refusal> {
    let has = row
        .casting
        .records
        .iter()
        .any(|c| c.flags & flag::ADDITIONAL != 0 && c.alt.kind == LIFE_X);
    if has
        && (!row.flex.is_empty()
            || row.counts != 0
            || row.targets.iter().any(|t| t.filter.reads_x()))
    {
        return Err("engine:additional cost X with another X".into());
    }
    Ok(has)
}
