//! `gx-scenario::run::engine::program::cr2_costs`: the `costs` lane's card-table
//! words compiled for the engine. Seams stub: nothing yet. `row` runs for
//! every def after the base row is built; `link` once after the base links;
//! `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_costs::TRIGGERS`).

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_costs::M;

/// The `costs` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The `costs` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if let Mutation::Cr2Costs(m) = mutation {
        mutants(m, d, row);
    }
    Ok(())
}

/// The `costs` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}

/// The wrong card tables of the lane's mutant group.
fn mutants(m: M, d: &Def, row: &mut Row) {
    match m {
        // CR 107.4d broken: {0} is one generic mana.
        M::ZeroCostCharged if d.cost.as_deref() == Some("{0}") => {
            row.cost[gx_prog::spell::GENERIC] = 1;
        }
        // CR 107.3g broken: X in a cost adds 2 to the mana value off the stack.
        M::XCountsOffStack if d.x => row.face.mana_value = row.face.mana_value.saturating_add(2),
        // CR 118.1 broken: an ability's cost parts past mana and tap are not paid.
        M::CostPartDropped => row.abilities.iter_mut().for_each(|a| a.legs.clear()),
        // CR 202.3a broken: no mana cost reads as value 1.
        M::NoCostValueOne if d.cost.is_none() => row.face.mana_value = 1,
        // CR 202.3 broken: the cost's amount of mana is not counted.
        M::ManaValueZero => row.face.mana_value = 0,
        M::ZeroCostCharged | M::XCountsOffStack | M::NoCostValueOne => {}
    }
}
