//! `gx-scenario::run::engine::program::cr2_delayed`: the `delayed` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_delayed::TRIGGERS`).

mod lasting;

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;

/// The `delayed` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The `delayed` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    lasting::row(d, mutation, row)
}

/// The `delayed` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    lasting::link(p, defs, ids, mutation)
}
