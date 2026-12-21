//! `gx-core::control::activate::potential::legs::order`: which permanents a
//! leg may take, and the sacrifice legs that met one taken or wanted
//! otherwise (CR 118.3, 601.2g, 605.3a, 701.21a; #6403).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Two legs that want one permanent, one with `{T}`, contest the walk: an
//! unpaid total is walked again (`one_pay`) with it kept, given or passed.

use gx_prog::spell::leg;
use gx_prog::spell_legs;

use super::{Pools, SLOT_WORDS, Skip, bit, is_hand_leg, set_bit};
use crate::control::activate::bar::{self, Lost};

impl Pools {
    /// Whether `c` is a candidate of `slot`'s leg of `kind`: [`Pools::excluded`]
    /// leaves it, and a sacrifice leg is not the first to meet the passed one,
    /// in its dry run or claim. With `{T}` on either leg (`tapper`), it contests
    /// the permanent another took, or its source when that one's leg took it
    /// (a cycle); without, a leg may still starve (#6653).
    pub(super) fn meets(
        &mut self,
        lost: Option<&Lost>,
        skip: Skip<'_>,
        (kind, slot, tap): (u8, u16, bool),
        c: u16,
    ) -> bool {
        if matches!(kind, leg::SACRIFICE | leg::SACRIFICE_OTHER) {
            let tapped = tap || bit(&self.tapper, c);
            let cycle = bit(&self.sac, slot) && bit(&self.sac_sources, c);
            for (s, on) in [(c, bit(&self.sac, c)), (slot, cycle)] {
                if tapped && on {
                    set_bit(&mut self.contest, s);
                }
            }
            if let Some((p, by)) = self.pass.filter(|&(p, _)| p == c) {
                if by == u16::MAX || by == slot {
                    self.pass = Some((p, slot));
                    set_bit(&mut self.contest, c);
                    return false;
                }
                // Engine point (CR 118.3): a later leg takes it only if untaken.
                if gx_state::mutant::on("sac-pass-taken-twice") {
                    return true;
                }
            }
        }
        !self.excluded(lost, skip, kind, slot, c)
    }
    /// Marks `slot` and what its leg took since `start` when it has `{T}`.
    pub(super) fn tapped_took(&mut self, tap: bool, start: &[u32; SLOT_WORDS], slot: u16) {
        if tap {
            for (t, (s, b)) in self.tapper.iter_mut().zip(self.sac.iter().zip(start)) {
                *t |= s & !b;
            }
            set_bit(&mut self.tapper, slot);
        }
    }
    pub(super) fn excluded(
        &self,
        lost: Option<&Lost>,
        skip: Skip<'_>,
        kind: u8,
        slot: u16,
        c: u16,
    ) -> bool {
        // A permanent whose own mana `one_pay` leaves out is skipped as a source only.
        let skipped = skip.is_some_and(|s| s.skipped(c) && self.alt != Some((c, true)));
        // The permanent `one_pay` keeps to its own mana is no other source's to take.
        let kept = self.alt == Some((c, false)) && c != slot;
        match kind {
            leg::SACRIFICE | leg::SACRIFICE_OTHER => {
                bit(&self.sac, c)
                    || skipped
                    || lost.is_some_and(|l| bar::lost_bit(l, 0, c) || bar::lost_bit(l, 1, c))
                    || (bit(&self.sac, slot) && bit(&self.sac_sources, c))
                    || kept
            }
            leg::TAP_UNTAPPED => {
                bit(&self.tapped, c)
                    || skipped
                    || lost.is_some_and(|l| bar::lost_bit(l, 1, c))
                    || kept
            }
            spell_legs::EXILE_FROM_GRAVEYARD => {
                bit(&self.yard, c) || skipped || lost.is_some_and(|l| bar::lost_bit(l, 0, c))
            }
            k if is_hand_leg(k) => bit(&self.hand, c) || skipped,
            _ => false,
        }
    }
}
