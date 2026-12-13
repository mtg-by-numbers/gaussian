//! `gx-core::control::activate::potential::met`: what a potential walk read
//! besides the seat's mana sources (CR 118.10, 601.2h).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use super::legs::Budget;
use crate::control::activate::SLOT_WORDS;

/// What a potential walk read besides the seat's mana sources, so that a caller
/// knows whether the walk less some slots would be another one
/// (`afford::less`).
pub(crate) struct Met {
    /// The permanents and cards some cost leg of a mana ability looked at as
    /// something to pay with (CR 118.10); `None` when no leg asked.
    seen: Option<[u32; SLOT_WORDS]>,
    /// Whether "tapped for mana" triggers of the seat added mana
    /// (`manatrig::bonus`): that walk's own legs are in `seen`.
    pub(crate) triggers: bool,
    /// Whether a source was changed for another (`convert`), which reads
    /// sources the walk did not name.
    starved: bool,
}
impl Met {
    /// Nothing walked yet. No constant: a constant's unused set would be copied.
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            seen: None,
            triggers: true,
            starved: true,
        }
    }
    /// Notes a walk over sources with no cost leg at all.
    #[inline]
    pub(crate) fn note_plain(&mut self) {
        (self.triggers, self.starved) = (false, false);
        self.seen = None;
    }
    /// Notes what the walk with `budget` met. In place: the set is copied only
    /// when a leg asked, and most walks have no such leg.
    #[inline]
    pub(super) fn note(
        met: Option<&mut Self>,
        budget: &Budget<'_>,
        triggers: Option<Option<[u32; SLOT_WORDS]>>,
    ) {
        let Some(m) = met else { return };
        (m.triggers, m.starved) = (triggers.is_some(), budget.starved());
        m.seen = budget.seen();
        // What the trigger walk's own legs looked at is read too.
        if let Some(Some(b)) = triggers {
            let s = m.seen.get_or_insert([0; SLOT_WORDS]);
            s.iter_mut().zip(b).for_each(|(a, b)| *a |= b);
        }
    }
    /// [`saw`](Self::saw) with the triggers left to the caller: whether a
    /// source was changed for another, or some slot of `set` was looked at.
    pub(crate) fn took(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.starved || self.looked(set)
    }
    fn looked(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.seen
            .as_ref()
            .is_some_and(|s| s.iter().zip(set).any(|(a, b)| a & b != 0))
    }
    /// Whether some slot of `set` was looked at as something to pay with, or may
    /// have been.
    pub(crate) fn saw(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.triggers || self.took(set)
    }
}
