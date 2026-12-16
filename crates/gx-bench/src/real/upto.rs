//! `gx-bench::real::upto`: the compiled up-to target masks (CR 115.1,
//! 601.2c; `gx_compile::layout::upto`) as `Program::up_to_targets` of
//! [`super::RealBook`] reads them, by routine id: a spell's is its card id,
//! an activated ability's `ABILITIES + card * 8 + i`, a trigger's
//! `trigger_routine(card, i)`.
//!
//! Cost: one row index per read, made only at a target stage.

use super::{ABILITIES, TRIGGERS, statics, trigger_split};
use gx_compile::layout::Row;

/// The up-to mask of the spell or ability whose routine is `routine` among
/// `rows` (card id = index + 1); 0 for any other routine.
pub fn of(rows: &[Row], routine: u16) -> u16 {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let mask = if let Some((c, i)) = trigger_split(routine) {
        row(c).and_then(|r| r.triggers.get(usize::from(i)).map(|t| t.up_to))
    } else if let Some(k) = routine.checked_sub(ABILITIES) {
        row(k / 8).and_then(|r| r.abilities.get(usize::from(k % 8)).map(|a| a.up_to))
    } else if routine < statics::BASE {
        row(routine).map(|r| r.up_to)
    } else {
        None
    };
    mask.unwrap_or(0)
}

/// The target-count mask of the spell or activated ability whose routine is
/// `routine` among `rows` (`Program::target_counts`); 0 for a trigger or any
/// other routine.
pub fn counts_of(rows: &[Row], routine: u16) -> u16 {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let mask = if routine >= TRIGGERS {
        None
    } else if let Some(k) = routine.checked_sub(ABILITIES) {
        row(k / 8).and_then(|r| r.abilities.get(usize::from(k % 8)).map(|a| a.counts))
    } else if routine < statics::BASE {
        row(routine).map(|r| r.counts)
    } else {
        None
    };
    mask.unwrap_or(0)
}

/// The target count the spell, activated ability or trigger whose routine is
/// `routine` among `rows` reads from the game (`Program::trigger_count`); `None`
/// for any other routine.
pub fn read_of(rows: &[Row], routine: u16) -> Option<gx_prog::spell::CountRead> {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    if let Some((c, i)) = trigger_split(routine) {
        row(c)?.triggers.get(usize::from(i))?.count_read
    } else if let Some(k) = routine.checked_sub(ABILITIES) {
        row(k / 8)?.abilities.get(usize::from(k % 8))?.count_read
    } else if routine < statics::BASE {
        row(routine)?.count_read
    } else {
        None
    }
}
