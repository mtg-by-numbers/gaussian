//! A cost that taps creatures for their total power (crew, saddle; CR 702.122a,
//! 702.171a), for `CanonSession`. The engine lists every creature that may be
//! tapped. The contract (`canon.rs` grain rule 3) lists those that help to
//! reach the number, which have positive power, and asks nothing while every
//! one of them is needed.

use gx_core::control::{Decision, activate, frame_at, player_rules};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_view::{ce::part::Program, chars, derive::Buffer};

use super::CanonSession;

/// The kind of a cost of total power, and the slot of the permanent it is of.
type Leg = (u8, usize);

impl<P: Program> CanonSession<'_, P> {
    /// The power still missing when `d` picks a creature for such a cost (0 or
    /// less once it is reached), with the kind of the cost and the slot of the
    /// permanent it is of, which say what a creature counts for (CR 702.122a,
    /// 702.171a, 609.4); `None`
    /// for any other decision. The decision is the pick list's `Choose` frame,
    /// whose running total the engine reports (`activate::progress`).
    pub(super) fn power_owed(&mut self, d: &Decision) -> Option<(i32, Leg)> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let at = activate::progress(r.frames, r.control.used, f)?;
        let ab = self.book.ability_by_routine(at.routine)?;
        let l = ab.costs.get(usize::from(at.leg))?;
        spell_legs::taps_power(l.kind).then(|| {
            let host = usize::from(ObjRef::from_u32(at.source).slot);
            (i32::from(l.n) - i32::from(at.power), (l.kind, host))
        })
    }

    /// The power the creature option `code` adds to the total, as the engine
    /// counts it for the leg `of` (CR 702.122a, 702.171a; `gx-core`'s
    /// `player_rules::tapped_power`).
    fn power_of(&mut self, code: u32, of: Leg) -> Option<i32> {
        let Action::Choose { n } = decode(code) else {
            return None;
        };
        let slot = usize::try_from(n.checked_sub(OBJECT_BASE)?).ok()?;
        let v = self.d.view();
        chars::power(&v, slot)?;
        i32::try_from(player_rules::tapped_power(
            self.book,
            self.g,
            &v,
            (slot, of.1, of.0),
        ))
        .ok()
    }

    /// The listing position to answer, unposed, when every creature of `codes`
    /// that helps is needed: without the weakest the rest do not reach the
    /// number.
    pub(super) fn crew_pick(&mut self, (owed, of): (i32, Leg), codes: &[u32]) -> Option<u16> {
        if owed <= 0 {
            return None;
        }
        let (mut first, mut sum, mut least) = (None, 0, i32::MAX);
        for (i, &c) in codes.iter().enumerate() {
            let Some(p) = self.power_of(c, of).filter(|&p| p > 0) else {
                continue;
            };
            first = first.or(Some(i as u16));
            (sum, least) = (sum + p, least.min(p));
        }
        first.filter(|_| sum - least < owed).inspect(|_| {
            self.elided += 1;
        })
    }

    /// Takes the creatures that do not help out of the options of `d`.
    pub(super) fn crew_options(&mut self, d: &Decision) {
        let Some((_, of)) = self.power_owed(d) else {
            return;
        };
        let mut cands = std::mem::take(&mut self.cands);
        cands.retain(|c| self.power_of(c.native_code, of).is_none_or(|p| p > 0));
        self.cands = cands;
    }
}
