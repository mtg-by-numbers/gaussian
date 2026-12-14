//! Coin-flip replacement routine: an effect states a flip's result (CR 705.3).

use gx_state::event::{Event, EventKind as K, Purpose};
use gx_view::repl_index::{self, ReplIndex, chance, routine};

use super::{ReplError, Rows, result};

fn apply(
    rows: &mut Rows<'_>,
    at: usize,
    e: &gx_state::store::d07_replacement::ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    match routine::form(e.routine) {
        routine::ADD if ev.cause == Purpose::Coin as u8 => {
            if gx_state::mutant::on("coin-stated-result-ignored") {
                return Ok(0);
            }
            if let Some(r) = rows.ev.get_mut(at) {
                *r = chance::with_result(&ev, u32::from(routine::arg(e.routine) & 1));
            }
            Ok(result::MODIFIED)
        }
        _ => Ok(0),
    }
}

/// Applies entry `i` to a coin roll row `at` (the chance twin of `apply_entry`).
pub(super) fn apply_entry(
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    (at, i): (usize, usize),
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    let bit = apply(rows, at, &e)?;
    rows.result |= bit;
    Ok(())
}

/// Whether coin qualifier `q` (CR 705.3) hears `ev`: a coin flip. Any other qualifier id passes
/// nothing.
pub(super) fn qual_ok(q: u8, ev: &Event) -> bool {
    q == chance::QUAL_COIN && ev.kind == K::Chance as u8 && ev.cause == Purpose::Coin as u8
}
