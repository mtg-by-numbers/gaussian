//! The fixed match list of one observed batch (08 "Observe"; D2).

use super::{MATCHES_INLINE, MAX_MATCHES, Match, TrigError};
use crate::act::lki::BeforeRow;
use gx_state::event::emit::pile::MAX_EXTRA;

/// Maximum pile-leave rows tracked per batch in working memory (CR 731.3, 713.8).
const MAX_PILE_LEAVES: usize = 8;

/// Extra component slots allocated when merged or melded permanents leave the battlefield in
/// phase 3 (`act::quiet::emit_pile_leave`): working memory, never saved, `None` on ordinary
/// batches.
pub(super) struct PileExtras {
    rows: [u16; MAX_PILE_LEAVES],
    slots: [[u16; MAX_EXTRA]; MAX_PILE_LEAVES],
    lens: [u8; MAX_PILE_LEAVES],
    n: u8,
}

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
pub struct Matches<'a> {
    pub(super) n: usize,
    /// Whether any `ZoneMove` row in phase 2 had nonzero kick bits (avoids a
    /// linear scan of `rows` inside `lki_image` on the common unkicked path).
    pub(super) any_kicks: bool,
    /// Whether any `ZoneMove` row in phase 2 had a nonzero facts word (the same
    /// scan, for the word `lki_image` keeps; D-ARCH1).
    pub(super) any_facts: bool,
    /// Whether an object the batch moves had a counter before it (CR 122.2) or was an attacker or a
    /// blocker (CR 509.1g).
    pub(crate) any_kept: bool,
    /// Whether phase 2's pull left `trig_index` fresh by the fresh mask (no
    /// live dynamic static condition): phase 4's no-pull test needs it.
    pub(super) fresh: bool,
    /// Whether the program has a choice of a source of damage (`gx_prog::rare::SOURCE_PICK`, CR 609.7a).
    pub(super) source_pick: bool,
    /// The matches, from the first push on.
    m: Option<[Match; MATCHES_INLINE]>,
    /// Each batch row's pre-batch zone, owner byte and kick bits, for a
    /// batch of at most [`SMALL_ROWS`] rows.
    before_small: [BeforeRow; SMALL_ROWS],
    /// The same for a longer batch.
    before_big: Option<[BeforeRow; MATCHES_INLINE]>,
    /// The long batch's lists ([`Spill`]), when it has more than
    /// [`MATCHES_INLINE`] rows: they replace the three above.
    spill: Option<&'a mut Spill>,
    /// Extra component slots of leaving merged/melded permanents in this batch (working memory).
    pile_extras: Option<PileExtras>,
}

/// The lists of a batch of up to [`MAX_MATCHES`] rows. A cold frame holds it
/// ([`with_matches`]); no other batch has one (D2: working memory).
pub struct Spill {
    m: [Match; MAX_MATCHES],
    before: [BeforeRow; MAX_MATCHES],
}

/// Runs `f` with the match list of a batch of `rows` rows: the inline one,
/// or, past [`MATCHES_INLINE`] rows, one over a [`Spill`] made in a cold frame.
#[inline(always)]
pub fn with_matches<R>(rows: usize, f: impl FnOnce(&mut Matches<'_>) -> R) -> R {
    if rows <= MATCHES_INLINE {
        return f(&mut Matches::new());
    }
    spilled(f)
}

/// Runs `f` with the match list over a [`Spill`], whatever the batch's rows:
/// a batch whose matches outgrew the in-place list starts again here.
#[inline(never)]
pub fn with_spill<R>(f: impl FnOnce(&mut Matches<'_>) -> R) -> R {
    spilled(f)
}

#[cold]
#[inline(never)]
fn spilled<R>(f: impl FnOnce(&mut Matches<'_>) -> R) -> R {
    let mut sp = Spill {
        m: [NO_MATCH; MAX_MATCHES],
        before: [BeforeRow::NONE; MAX_MATCHES],
    };
    let mut m = Matches::new();
    m.spill = Some(&mut sp);
    f(&mut m)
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

impl Matches<'_> {
    /// No matches.
    #[inline(always)]
    pub fn new() -> Self {
        Self {
            n: 0,
            any_kicks: false,
            any_facts: false,
            any_kept: false,
            fresh: false,
            source_pick: false,
            m: None,
            before_small: [BeforeRow::NONE; SMALL_ROWS],
            before_big: None,
            spill: None,
            pile_extras: None,
        }
    }
    /// The matches so far.
    pub fn as_slice(&self) -> &[Match] {
        if let Some(sp) = &self.spill {
            return sp.m.get(..self.n).unwrap_or(&[]);
        }
        self.m.as_ref().and_then(|m| m.get(..self.n)).unwrap_or(&[])
    }
    /// The matches so far, mutably.
    pub(super) fn as_mut_slice(&mut self) -> &mut [Match] {
        if let Some(sp) = &mut self.spill {
            return sp.m.get_mut(..self.n).unwrap_or(&mut []);
        }
        self.m
            .as_mut()
            .and_then(|m| m.get_mut(..self.n))
            .unwrap_or(&mut [])
    }
    /// Makes the in-place list, before its first match: out of line, so that [`Self::push`] is small.
    #[cold]
    #[inline(never)]
    fn open(&mut self) {
        self.m = Some([NO_MATCH; MATCHES_INLINE]);
    }
    pub(super) fn push(&mut self, x: Match) -> Result<(), TrigError> {
        let cap = self.capacity() as u32;
        let m = match &mut self.spill {
            Some(sp) => &mut sp.m[..],
            None => {
                if self.m.is_none() {
                    self.open();
                }
                self.m.as_mut().map_or(&mut [][..], |m| &mut m[..])
            }
        };
        let slot = m.get_mut(self.n).ok_or(TrigError::Matches(cap))?;
        *slot = x;
        self.n += 1;
        Ok(())
    }
    /// Each batch row's pre-batch row, as phase 2 recorded it.
    pub(crate) fn before(&self) -> &[BeforeRow] {
        if let Some(sp) = &self.spill {
            return &sp.before;
        }
        match &self.before_big {
            Some(b) => b,
            None => &self.before_small,
        }
    }
    /// The pre-batch rows to fill for a batch of `rows` rows.
    pub(super) fn before_for(&mut self, rows: usize) -> &mut [BeforeRow] {
        if let Some(sp) = &mut self.spill {
            &mut sp.before
        } else if rows <= SMALL_ROWS {
            &mut self.before_small
        } else {
            self.before_big
                .get_or_insert([BeforeRow::NONE; MATCHES_INLINE])
        }
    }
    /// The most rows (and matches) this list holds.
    pub(super) fn capacity(&self) -> usize {
        if self.spill.is_some() {
            MAX_MATCHES
        } else {
            MATCHES_INLINE
        }
    }
}

impl Matches<'_> {
    /// Whether phase 2 left `trig_index` fresh by the fresh mask.
    pub(crate) fn fresh(&self) -> bool {
        self.fresh
    }
    /// Whether any row in this batch left as a merged or melded permanent with extra component
    /// slots (`emit_pile_leave`). One byte test on ordinary batches.
    #[inline(always)]
    pub(super) fn has_pile_extras(&self) -> bool {
        self.pile_extras.is_some()
    }
    /// Records the extra component slots allocated for pile-leave row `row` in phase 3.
    #[cold]
    #[inline(never)]
    pub(crate) fn record_pile_extras(&mut self, row: usize, extra: &[u16]) {
        if extra.is_empty() {
            return;
        }
        let pe = self.pile_extras.get_or_insert(PileExtras {
            rows: [0; MAX_PILE_LEAVES],
            slots: [[0; MAX_EXTRA]; MAX_PILE_LEAVES],
            lens: [0; MAX_PILE_LEAVES],
            n: 0,
        });
        let idx = usize::from(pe.n);
        let (Some(r_dst), Some(s_dst), Some(l_dst)) = (
            pe.rows.get_mut(idx),
            pe.slots.get_mut(idx),
            pe.lens.get_mut(idx),
        ) else {
            return;
        };
        let k = extra.len().min(MAX_EXTRA);
        *r_dst = row as u16;
        for (dst, &src) in s_dst.iter_mut().zip(extra.iter().take(k)) {
            *dst = src;
        }
        *l_dst = k as u8;
        pe.n += 1;
    }
    /// Returns the extra component slots recorded for row `row`, if any.
    #[cold]
    #[inline(never)]
    pub(super) fn pile_extras_of(&self, row: usize) -> Option<([u16; MAX_EXTRA], u8)> {
        let pe = self.pile_extras.as_ref()?;
        let r = u16::try_from(row).ok()?;
        let n = usize::from(pe.n);
        for ((&pr, &slots), &len) in pe.rows.iter().zip(&pe.slots).zip(&pe.lens).take(n) {
            if pr == r {
                return Some((slots, len));
            }
        }
        None
    }
}

impl Default for Matches<'_> {
    fn default() -> Self {
        Self::new()
    }
}
