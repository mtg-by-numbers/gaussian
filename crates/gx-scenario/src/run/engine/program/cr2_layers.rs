//! `gx-scenario::run::engine::program::cr2_layers`: the `layers` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_layers::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;

/// The `layers` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The `layers` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    _row: &mut Row,
) -> Result<(), String> {
    Ok(())
}

/// The `layers` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
