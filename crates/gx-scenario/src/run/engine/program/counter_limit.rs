//! `gx-scenario::run::engine::program::counter_limit`: the `counter-limit` word
//! compiled for the engine (CR 704.5r): a face's one counter kind and the most
//! it carries, read through `Program::counter_limit`.

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;

/// The word adds no trigger event.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The def's limit, on its row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    row.counter_limit = d.counter_limit;
    Ok(())
}

/// Nothing to link: the limits are read off the rows.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}

/// Whether any row states a limit (`Program::has_counter_limits`).
pub(super) fn any(p: &ScenarioProgram) -> bool {
    p.rows.iter().any(|r| r.counter_limit.is_some())
}

/// `Program::counter_limit`: the printed face's limit.
pub(super) fn of(p: &ScenarioProgram, card: u16, face: u8) -> Option<(u8, u16)> {
    p.face_at(card, face).and_then(|r| r.counter_limit)
}
