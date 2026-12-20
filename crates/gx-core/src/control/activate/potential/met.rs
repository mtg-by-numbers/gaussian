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
    /// Whether some life-cost mana ability got less than its life covers
    /// because another took the life first (CR 119.4): a payment the supply
    /// does not cover may be covered by a walk for that payment alone
    /// ([`super::pays_for_life`]).
    pub(crate) life_short: bool,
}
impl Met {
    /// Nothing walked yet. No constant: a constant's unused set would be copied.
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            seen: None,
            triggers: true,
            starved: true,
            life_short: false,
        }
    }
    /// Notes a walk over sources with no cost leg at all.
    #[inline]
    pub(crate) fn note_plain(&mut self) {
        (self.triggers, self.starved, self.life_short) = (false, false, false);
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
        m.life_short = budget.life.short;
        m.seen = budget.seen();
        // What the trigger walk's own legs looked at is read too.
        if let Some(Some(b)) = triggers {
            let s = m.seen.get_or_insert([0; SLOT_WORDS]);
            s.iter_mut().zip(b).for_each(|(a, b)| *a |= b);
        }
    }
    /// Whether a source was changed for another, or any slot was looked at as
    /// something a mana ability's cost leg may pay with.
    pub(crate) fn took_any(&self) -> bool {
        self.starved
            || self
                .seen
                .as_ref()
                .is_some_and(|s| s.iter().any(|&w| w != 0))
    }
    /// Whether a source was changed for another, or some slot of `set` was
    /// looked at as something to pay with.
    pub(crate) fn took(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.starved || self.looked(set)
    }
    /// Whether a source was changed for another, or `slot` was looked at as
    /// something a mana ability's cost leg may pay with.
    pub(crate) fn took_slot(&self, slot: u16) -> bool {
        self.starved || self.saw(slot)
    }
    /// Whether `slot` was looked at as something a mana ability's cost leg may
    /// pay with ([`Self::took_slot`] without a changed source).
    pub(crate) fn saw(&self, slot: u16) -> bool {
        self.seen.as_ref().is_some_and(|s| {
            s.get(usize::from(slot) / 32)
                .is_some_and(|&w| w & (1 << (slot % 32)) != 0)
        })
    }
    fn looked(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.seen
            .as_ref()
            .is_some_and(|s| s.iter().zip(set).any(|(a, b)| a & b != 0))
    }
}
