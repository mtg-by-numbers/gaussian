//! `gx-scenario::run::engine::program::cr2_queries`: the `queries` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_queries::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_queries::{M, first_seat_only};

/// The `queries` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// Splits a union routine's single `BATCH_OPEN`..`BATCH_CLOSE` back into
/// separate batches per arm (pre-loop arm flushed before `BATCH_OPEN`, loop arm
/// inside `BATCH_OPEN`..`BATCH_CLOSE`), preserving op count so jump PCs stay
/// valid; falls back to per-object batches when no arm precedes the loop.
fn split_union_batch(t: &str) -> String {
    let mut ops: Vec<&str> = t.split(';').collect();
    let open = ops.iter().position(|s| s.trim() == "BATCH_OPEN");
    let loop_at = ops.iter().position(|s| {
        let s = s.trim();
        s.starts_with("FOR_EACH_OBJ") || s.starts_with("FOR_EACH_SEAT")
    });
    if let (Some(open), Some(loop_at)) = (open, loop_at)
        && open + 1 < loop_at
    {
        let batch_open = ops.remove(open);
        ops.insert(loop_at - 1, batch_open);
        return ops.join(";");
    }
    t.replace("BATCH_OPEN;", "LOAD r5, #0;")
        .replace("BATCH_CLOSE;", "LOAD r5, #0;")
}

/// The routine text a wrong engine of this lane runs in place of `t`.
fn rewrite(m: M, t: &str) -> String {
    let swap = |t: &str, from: &str, to: &str| {
        t.split(';')
            .map(|s| match s.trim_start().strip_prefix(from) {
                Some(rest) => format!(" {to}{rest}"),
                None => s.to_string(),
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    match m {
        M::NameSharesAsDiffers => swap(t, "NAME_SHARES", "NAME_DIFFERS"),
        M::NameDiffersAsShares => swap(t, "NAME_DIFFERS", "NAME_SHARES"),
        M::NamesAlwaysDistinct => swap(t, "NAMES_DISTINCT r3, #0", "LOAD r3, #1"),
        M::BasePtCurrent => swap(t, "BASE_PT r1, r0, #0", "GET r1, r0, #1"),
        M::TargetCountLegalOnly => swap(t, "TARGET_COUNT r1, r0", "LOAD r1, #1"),
        M::TargetsAnyAsOnly => swap(t, "TARGETS_ANY", "TARGETS_ONLY"),
        M::TargetsOnlyAsAny => swap(t, "TARGETS_ONLY", "TARGETS_ANY"),
        M::UntargetedNeedsTarget
        | M::SameTargetRefused
        | M::EquipUntargeted
        | M::RevealMovesCard
        | M::RevealTwiceHides
        | M::LookAtFirstSeat
        | M::ShuffleKeepsReveal => t.to_string(),
        M::OneAtATime => t
            .replace("BATCH_OPEN;", "LOAD r5, #0;")
            .replace("BATCH_CLOSE;", "LOAD r5, #0;"),
        M::UnionArmsSplit => split_union_batch(t),
        // A routine's `REVEAL o, mask` looks at the card for the routine's
        // controller only instead of revealing it to all players (a seat
        // operand, so the routine assembles; an `op` action's mask
        // is the mutation's `regs` hook).
        M::RevealToFirstSeat => t
            .split(';')
            .map(|s| match s.trim_start().strip_prefix("REVEAL ") {
                Some(rest) => format!(
                    " LOOK_AT {}, ctx.controller",
                    rest.split(',').next().unwrap_or("")
                ),
                None => s.to_string(),
            })
            .collect::<Vec<_>>()
            .join(";"),
        M::StopsWhenGone => t.replace("EXILE ctx.self;", "EXILE ctx.self; RET;"),
        M::EachStepPerSeat => first_seat_only(t),
    }
}

/// The `queries` lane's part of def `i`'s row: under one of its wrong
/// engines, the def's routine is read as `rewrite` has it.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if mutation == Mutation::EquipUntargeted {
        for a in &mut row.abilities {
            a.targets.clear();
        }
    }
    if let (Mutation::Cr2Queries(m), Some(t)) = (mutation, d.does.as_deref()) {
        row.ops = super::routine(Some(&rewrite(m, t)))?;
        if m == M::UntargetedNeedsTarget && row.spell && row.targets.is_empty() {
            // The battlefield (zone bit 2), creatures only.
            row.targets
                .push(gx_prog::spell::Target::plain(1 << 2, 1 << 3, false));
        }
    }
    Ok(())
}

/// The `queries` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
