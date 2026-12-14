//! `gx-compile::casting::yard`: the keywords that let a card be cast from its
//! owner's graveyard for an extra cost: retrace (CR 702.81a), jump-start (CR
//! 702.133a) and escape (CR 702.138a).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#algorithms).

use super::{Refusal, Rows, alternative, flag, prog, push_unique};
use crate::filter::Subtypes;

/// CR 702.138a: escape's one graveyard permission. The cost is mana and one
/// move of other graveyard cards to exile; its mana is the record's `pips`, the
/// move its one `alt` leg. Beside any other way to cast with a leg, or a
/// second permission from the graveyard, it refuses `engine:escape cost`.
pub(super) fn escape(c: &gx_ir::cost::Cost, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let bad = || "engine:escape cost".to_owned();
    if rows.records.iter().any(|r| {
        r.alternative() || r.alt.kind != 0 || r.flashback() || r.retrace() || r.jump_start()
    }) {
        return Err(bad());
    }
    let mut r = alternative(c, st)?;
    if r.alt.kind != gx_prog::spell_legs::EXILE_FROM_GRAVEYARD {
        return Err(bad());
    }
    // Wrong compile (CR 702.138a): the exile leg takes any card, the escaping
    // card too, not only the others.
    if crate::toggle::on("escape-exiles-any-card") {
        r.alt.filter = gx_prog::filter::Filter::ANY;
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::ESCAPE,
            ..r
        },
    )
}

/// CR 601.3, 118.9: a graveyard cast for a cost of mana and one other part
/// (a sacrifice, say) that is no escape: its mana is the record's `pips`, the
/// part its one `alt` leg, and what enters is not marked. Beside any other way
/// to cast with a leg, or a second permission from the graveyard, it refuses
/// `engine:yard cost`.
pub(super) fn yard_cost(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let bad = || "engine:yard cost".to_owned();
    if rows.records.iter().any(|r| {
        r.alternative()
            || r.alt.kind != 0
            || r.flashback()
            || r.retrace()
            || r.jump_start()
            || r.escape()
            || r.yard_cost()
    }) {
        return Err(bad());
    }
    let mut r = alternative(c, st)?;
    if r.alt.kind == 0 {
        return Err(bad());
    }
    // Wrong compile (CR 118.9, 601.2h): the cost's non-mana leg is dropped.
    if crate::toggle::on("yard-cost-leg-dropped") {
        r.alt = prog::Casting::NONE.alt;
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::YARD_COST,
            ..r
        },
    )
}

/// CR 702.81a: retrace grants a graveyard cast permission with a required
/// discard-a-land additional cost. Multiple instances are redundant; never
/// combined with an alternative cost or another non-mana cost leg (stage
/// `COSTS` pays one leg per cast).
pub(super) fn retrace(rows: &mut Rows) -> Result<(), Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0)
    {
        return Err("engine:retrace cost".into());
    }
    if crate::toggle::on("retrace-not-compiled") {
        return Ok(());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::RETRACE,
            ..Default::default()
        },
    )
}

/// CR 702.133a: jump-start grants a graveyard cast permission with a required
/// discard-a-card additional cost, like retrace's; refused beside an
/// alternative cost or another leg, and a second instance is redundant.
pub(super) fn jump_start(rows: &mut Rows) -> Result<(), Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.retrace())
    {
        return Err("engine:jump-start cost".into());
    }
    if crate::toggle::on("jump-start-not-compiled") {
        return Ok(());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::JUMP_START,
            ..Default::default()
        },
    )
}
