//! A cost that taps creatures for their total power (crew, saddle; CR 702.122a,
//! 702.171a), for `CanonSession`. The engine lists every creature that may be
//! tapped. The contract (`canon.rs` grain rule 3) lists those that help to
//! reach the number, which have positive power, and asks nothing while every
//! one of them is needed.

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, activate, frame_at};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::{ce::part::Program, chars, derive::Buffer};

use super::CanonSession;

/// The cost plan's `x` word, where the engine keeps the total tapped so far
/// (`gx-core`'s `costs::tap::TOTAL_AT`, private to the engine).
const TOTAL_AT: usize = offset_of!(CastFrame, plan) + 14;

impl<P: Program> CanonSession<'_, P> {
    /// The power still missing when `d` picks a creature for such a cost (0 or
    /// less once it is reached), and whether the cost is crew's (only crew
    /// counts the power bonus, CR 702.122a, not saddle, CR 702.171a); `None`
    /// for any other decision.
    pub(super) fn power_owed(&mut self, d: &Decision) -> Option<(i32, bool)> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        if f.kind != FrameKind::Activate || f.pc != activate::stage::COSTS {
            return None;
        }
        let at = usize::from(f.at);
        let word = |off: usize| {
            let b = r.frames.get(at + off..at + off + 2)?;
            Some(u16::from_le_bytes([b[0], b[1]]))
        };
        let part = *r.frames.get(at + offset_of!(CastFrame, part))?;
        let total = word(TOTAL_AT)?.cast_signed();
        let ab = self
            .book
            .ability_by_routine(word(offset_of!(CastFrame, ability))?)?;
        let l = ab.costs.get(usize::from(part & 15))?;
        spell_legs::taps_power(l.kind)
            .then(|| (i32::from(l.n) - i32::from(total), l.kind == leg::TAP_POWER))
    }

    /// The power the creature option `code` adds to the total, as the engine
    /// counts it: for crew (`crew`), a creature that "crews Vehicles as though
    /// its power were 2 greater" adds that much more (CR 702.122a; `gx-core`'s
    /// `costs::tap`); saddle adds the plain power (CR 702.171a).
    fn power_of(&mut self, code: u32, crew: bool) -> Option<i32> {
        let Action::Choose { n } = decode(code) else {
            return None;
        };
        let slot = usize::try_from(n.checked_sub(OBJECT_BASE)?).ok()?;
        let v = self.d.view();
        let bonus = if crew && chars::crew_bonus(&v, slot) {
            chars::ch_flag::spare::CREW_BONUS_POWER
        } else {
            0
        };
        chars::power(&v, slot).map(|p| i32::from(p) + bonus)
    }

    /// The listing position to answer, unposed, when every creature of `codes`
    /// that helps is needed: without the weakest the rest do not reach the
    /// number.
    pub(super) fn crew_pick(&mut self, (owed, crew): (i32, bool), codes: &[u32]) -> Option<u16> {
        if owed <= 0 {
            return None;
        }
        let (mut first, mut sum, mut least) = (None, 0, i32::MAX);
        for (i, &c) in codes.iter().enumerate() {
            let Some(p) = self.power_of(c, crew).filter(|&p| p > 0) else {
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
        let Some((_, crew)) = self.power_owed(d) else {
            return;
        };
        let mut cands = std::mem::take(&mut self.cands);
        cands.retain(|c| self.power_of(c.native_code, crew).is_none_or(|p| p > 0));
        self.cands = cands;
    }
}
