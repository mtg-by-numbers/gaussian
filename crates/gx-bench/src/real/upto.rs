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

/// The run word of the spell or activated ability whose routine is `routine` among `rows`
/// (`Program::run_word`; CR 601.2c, 107.3): 0 for a trigger or any other routine.
pub fn run_word_of(rows: &[Row], routine: u16) -> u8 {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let at = if let Some((c, i)) = trigger_split(routine) {
        row(c).and_then(|r| r.triggers.get(usize::from(i)).map(|t| t.run_word))
    } else if let Some(k) = routine.checked_sub(ABILITIES) {
        row(k / 8).and_then(|r| r.abilities.get(usize::from(k % 8)).map(|a| a.run_word))
    } else if routine < statics::BASE {
        row(routine).map(|r| r.run_word)
    } else {
        None
    };
    at.unwrap_or(0)
}

/// The target-total caps of the spell, activated ability or trigger whose
/// routine is `routine` among `rows` (`Program::target_totals`; CR 601.2c).
pub fn totals_of(rows: &[Row], routine: u16) -> &[gx_prog::spell::TargetTotal] {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let got = if let Some((c, i)) = trigger_split(routine) {
        row(c).and_then(|r| r.triggers.get(usize::from(i)).map(|t| &t.totals))
    } else if let Some(k) = routine.checked_sub(ABILITIES) {
        row(k / 8).and_then(|r| r.abilities.get(usize::from(k % 8)).map(|a| &a.totals))
    } else if routine < statics::BASE {
        row(routine).map(|r| &r.totals)
    } else {
        None
    };
    got.map_or(&[], Vec::as_slice)
}

/// Whether any spell, ability or trigger of `rows` has a target-total cap; read once, when
/// the book is built (the environment asks per decision).
pub fn any_totals(rows: &[Row]) -> bool {
    rows.iter().any(|r| {
        !r.totals.is_empty()
            || r.abilities.iter().any(|a| !a.totals.is_empty())
            || r.triggers.iter().any(|t| !t.totals.is_empty())
    })
}

fn ability_of(rows: &[Row], routine: u16) -> Option<&gx_compile::layout::AbilityRow> {
    if trigger_split(routine).is_some() {
        return None;
    }
    let k = routine.checked_sub(ABILITIES)?;
    rows.get(usize::from(k / 8).checked_sub(1)?)?
        .abilities
        .get(usize::from(k % 8))
}

/// Whether the cost of the activated ability whose routine is `routine` among `rows` prints `{0}`
/// (`Program::prints_zero_mana`; CR 118.5, 602.1a): false for any other routine.
pub fn zero_mana_of(rows: &[Row], routine: u16) -> bool {
    ability_of(rows, routine).is_some_and(|a| a.zero_mana)
}

/// The sort of the activated ability whose routine is `routine` among `rows` (`Program::ability_sort`).
pub fn sort_of(rows: &[Row], routine: u16) -> u8 {
    ability_of(rows, routine).map_or(0, |a| a.sort)
}

/// Whether the activated mana ability whose routine is `routine` among `rows` is one printed
/// ability with the one before it (`Program::mana_with_prev`; CR 106.1, 605.3c): false for any
/// other routine.
pub fn mana_with_prev_of(rows: &[Row], routine: u16) -> bool {
    ability_of(rows, routine).is_some_and(|a| a.mana_with_prev)
}

/// Whether some spell or activated ability among `rows` has a run word
/// (`Program::has_run_words`; CR 601.2c, 107.3a).
pub fn any_run_word(rows: &[Row]) -> bool {
    rows.iter().any(|r| {
        r.run_word != 0
            || r.abilities.iter().any(|a| a.run_word != 0)
            || r.triggers.iter().any(|t| t.run_word != 0)
    })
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

/// `Program`'s target-count facts (up-to masks, counts, totals, read counts)
/// from the rows of [`super::RealBook`], for its impl.
macro_rules! count_methods {
    ($s:ident) => {
        fn up_to_targets(&$s, r: u16) -> u16 {
            $crate::real::upto::of(&$s.rows, r)
        }
        fn target_counts(&$s, r: u16) -> u16 {
            $crate::real::upto::counts_of(&$s.rows, r)
        }
        fn run_word(&$s, r: u16) -> u8 {
            $crate::real::upto::run_word_of(&$s.rows, r)
        }
        fn prints_zero_mana(&$s, r: u16) -> bool {
            $crate::real::upto::zero_mana_of(&$s.rows, r)
        }
        fn ability_sort(&$s, r: u16) -> u8 {
            $crate::real::upto::sort_of(&$s.rows, r)
        }
        fn mana_with_prev(&$s, r: u16) -> bool {
            $crate::real::upto::mana_with_prev_of(&$s.rows, r)
        }
        fn has_run_words(&$s) -> bool {
            $s.runs
        }
        fn target_totals(&$s, r: u16) -> &[gx_prog::spell::TargetTotal] {
            $crate::real::upto::totals_of(&$s.rows, r)
        }
        fn has_target_totals(&$s) -> bool {
            $s.totals
        }
        fn trigger_count(&$s, r: u16) -> Option<gx_prog::spell::CountRead> {
            $crate::real::upto::read_of(&$s.rows, r)
        }
    };
}
pub(crate) use count_methods;
