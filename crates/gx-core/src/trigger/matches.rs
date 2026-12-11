//! The fixed match list of one observed batch (08 "Observe"; D2).

use super::{MAX_MATCHES, Match, TrigError};
use crate::act::lki::BeforeRow;

/// A fixed list of matches (D2: working memory; never crosses a decision).
///
/// Nearly every observed batch matches nothing, so neither full-size array
/// is written when the list is made: the match rows are zero-filled at the
/// first push, and a batch of at most [`SMALL_ROWS`] rows keeps its
/// pre-batch rows in a short array. Every read sees what the full arrays
/// held: a match row past `n` is never read, and a pre-batch row past the
/// short array reads as `BeforeRow::NONE`
/// (`collect`'s `get`) or is never reached (`BeforeRow::find` zips with the
/// rows of the same batch, or with `leave_combat`'s at most 16).
pub struct Matches {
    pub(super) n: usize,
    /// Whether any `ZoneMove` row in phase 2 had nonzero kick bits (avoids a
    /// linear scan of `rows` inside `lki_image` on the common unkicked path).
    pub(super) any_kicks: bool,
    /// Whether any `ZoneMove` row in phase 2 had a nonzero facts word (the same
    /// scan, for the word `lki_image` keeps; D-ARCH1).
    pub(super) any_facts: bool,
    /// Whether phase 2's pull left `trig_index` fresh by the fresh mask (no
    /// live dynamic static condition): phase 4's no-pull test needs it.
    pub(super) fresh: bool,
    /// The matches, from the first push on.
    m: Option<[Match; MAX_MATCHES]>,
    /// Each batch row's pre-batch zone, owner byte and kick bits, for a
    /// batch of at most [`SMALL_ROWS`] rows.
    before_small: [BeforeRow; SMALL_ROWS],
    /// The same for a longer batch.
    before_big: Option<[BeforeRow; MAX_MATCHES]>,
}

/// Batch rows whose pre-batch rows [`Matches`] keeps without its full-size
/// array: `leave_combat`'s removals come at most 16 at a time.
const SMALL_ROWS: usize = 16;

const NO_MATCH: Match = Match {
    entry: 0,
    row: 0,
    from: 0,
    ctl: 0,
    subject: 0,
    amount: 0,
};

impl Matches {
    /// No matches.
    #[inline(always)]
    pub fn new() -> Self {
        Self {
            n: 0,
            any_kicks: false,
            any_facts: false,
            fresh: false,
            m: None,
            before_small: [BeforeRow::NONE; SMALL_ROWS],
            before_big: None,
        }
    }
    /// The matches so far.
    pub fn as_slice(&self) -> &[Match] {
        self.m.as_ref().and_then(|m| m.get(..self.n)).unwrap_or(&[])
    }
    /// The matches so far, mutably.
    pub(super) fn as_mut_slice(&mut self) -> &mut [Match] {
        self.m
            .as_mut()
            .and_then(|m| m.get_mut(..self.n))
            .unwrap_or(&mut [])
    }
    pub(super) fn push(&mut self, x: Match) -> Result<(), TrigError> {
        let m = self.m.get_or_insert([NO_MATCH; MAX_MATCHES]);
        let slot = m.get_mut(self.n).ok_or(TrigError::Full)?;
        *slot = x;
        self.n += 1;
        Ok(())
    }
    /// Each batch row's pre-batch row, as phase 2 recorded it.
    pub(crate) fn before(&self) -> &[BeforeRow] {
        match &self.before_big {
            Some(b) => b,
            None => &self.before_small,
        }
    }
    /// The pre-batch rows to fill for a batch of `rows` rows.
    pub(super) fn before_for(&mut self, rows: usize) -> &mut [BeforeRow] {
        if rows <= SMALL_ROWS {
            &mut self.before_small
        } else {
            self.before_big
                .get_or_insert([BeforeRow::NONE; MAX_MATCHES])
        }
    }
}

impl Matches {
    /// Whether phase 2 left `trig_index` fresh by the fresh mask.
    pub(crate) fn fresh(&self) -> bool {
        self.fresh
    }
}

impl Default for Matches {
    fn default() -> Self {
        Self::new()
    }
}
