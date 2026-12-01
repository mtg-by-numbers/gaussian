//! `gx-scenario::run::engine::program::cr2_pwbattle`: the `pwbattle` lane's
//! card-table words compiled for the engine (CR 209.1, 210.1, 306.5b, 310.4b).
//!
//! `row` compiles `loyalty N` and `defense N` into `row.entry.counters` using
//! `sba_cand::counter::{LOYALTY, DEFENSE}`. `link` runs once after the base
//! links; `TRIGGERS` maps the lane's `triggered` event words
//! (`dsl::words::cr2_pwbattle::TRIGGERS`).

use super::{Ids, PLANESWALKER, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_pwbattle::M;
use gx_prog::enter::Entry;
use gx_view::sba_cand::counter as obj;

/// Battle card-type bit (02-signature `types` bit 1).
const BATTLE: u16 = 1 << 1;

/// The `pwbattle` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// Appends one `(id, count)` entry counter to `entry` when `count > 0`.
fn push_counter(entry: &mut Entry, id: u8, n: u8) -> Result<(), String> {
    if n == 0 {
        return Ok(());
    }
    if let Some(slot) = entry.counters.iter_mut().find(|(_, count)| *count == 0) {
        *slot = (id, n);
        Ok(())
    } else {
        Err("a def has at most 2 entry counters".into())
    }
}

/// The `pwbattle` lane's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    let w = &d.cr2_pwbattle;
    if let Some(n) = w.loyalty
        && row.face.types & PLANESWALKER != 0
        && mutation != Mutation::Cr2Pwbattle(M::NoLoyaltyEntry)
    {
        push_counter(&mut row.entry, obj::LOYALTY, n)?;
    }
    if let Some(n) = w.defense
        && row.face.types & BATTLE != 0
        && mutation != Mutation::Cr2Pwbattle(M::NoDefenseEntry)
    {
        push_counter(&mut row.entry, obj::DEFENSE, n)?;
    }
    Ok(())
}

/// The `pwbattle` lane's links between rows, after every row is built.
pub(super) fn link(
    _p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _mutation: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}
