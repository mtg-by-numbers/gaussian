//! Payments that only the extra mana of a tap makes possible (D-XPAR1;
//! CR 601.2g, 605.1b, 605.4a; `canon.rs` grain rule 2): a permanent may
//! add mana of its own each time another is tapped for some.
//!
//! The plan counts what each ability itself adds, and is made again after a tap
//! that made more (`canon_mana_again.rs`). Where no set pays that way but the
//! engine offers the payment, each source counts with all that one tap of it
//! adds now, read off a trial: the step is taken, the pool read, and the state
//! put back.

use gx_core::control::{Decision, Env, Outcome, apply};
use gx_state::event::mana as unit;
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;

use super::CanonSession;
use super::yield_::LinearYield;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

impl<P: Program> CanonSession<'_, P> {
    pub(in crate::canon_adapter) fn compute_mana_plan(
        &mut self,
        d: &Decision,
        codes: &[u32],
    ) -> Result<(), &'static str> {
        let plain = self.plan_in_budget(d, codes);
        if plain != Err("best") || !self.book.has_mana_trigger() {
            return plain;
        }
        self.mana_plan.trial = Some(*d);
        let extra = self.plan_in_budget(d, codes);
        self.mana_plan.trial = None;
        extra
    }

    fn plan_in_budget(&mut self, d: &Decision, codes: &[u32]) -> Result<(), &'static str> {
        match self.plan_with(d, codes, false) {
            Err("life") => self.plan_with(d, codes, true),
            res => res,
        }
    }

    /// What entry `idx` of the payment window's list adds with the triggers it
    /// sets off, when a trial is asked for; else `own`, what it adds itself.
    /// A trial that makes no more, or mana the payment does not admit, is `own`.
    pub(super) fn with_extra(
        &mut self,
        idx: usize,
        own: Option<LinearYield>,
        admit: u128,
    ) -> Option<LinearYield> {
        let (Some(d), Some(y), Ok(idx)) = (self.mana_plan.trial, own, u16::try_from(idx)) else {
            return own;
        };
        let before = gx_core::mana::pool(self.g, d.seat);
        let saved = crate::canon_state::Saved::take(self.g, self.d, self.x);
        let done = {
            let mut rng = CountingRng::new(0);
            let mut env = Env::new(&mut rng, self.book, &mut *self.x);
            apply::<NoJournal, (), St, CountingRng>(self.g, self.d, &mut (), &mut env, d.tag, idx)
        };
        let after = gx_core::mana::pool(self.g, d.seat);
        saved.restore(self.g, self.d, self.x);
        let had = |key| {
            let same = before.iter().filter(|&&c| unit::key_of(c) == key);
            same.map(|&c| unit::count(c)).sum::<u16>()
        };
        let mut all = LinearYield::EMPTY;
        for &c in after.iter().filter(|&&c| unit::count(c) > 0) {
            let more = unit::count(c).saturating_sub(had(unit::key_of(c)));
            if more > 0 && gx_core::mana::admits(admit, unit::key_of(c)) {
                let more = u8::try_from(more).unwrap_or(u8::MAX);
                all.push(unit::word(unit::key_of(c), more))?;
            }
        }
        // A step that ends the payment (what it adds, a sacrifice trigger's too, pays the rest) leaves nothing in the
        // pool to read: it added at least what the pool did not cover (`mana::owed`), which is what it counts for.
        if let Ok(Outcome::Decision(next)) = done
            && (next.kind, next.topic) != (d.kind, d.topic)
            && let Some(rest) = self.paid_by(&d, &before, admit)
            && rest.total > y.total
        {
            return Some(rest);
        }
        Some(if done.is_ok() && all.total > y.total {
            all
        } else {
            y
        })
    }

    /// The mana the pool `before` left owed for the locked cost of `d`, as one yield; `None` for none, or for a snow
    /// pip, whose units the trial does not name.
    fn paid_by(&mut self, d: &Decision, before: &[u32], admit: u128) -> Option<LinearYield> {
        let pips = self.locked_pips(d)?;
        let cells = <&[u32; unit::CELLS]>::try_from(before).ok()?;
        let owed = gx_core::mana::owed(cells, &pips, admit);
        if owed.get(6).copied().unwrap_or(0) > 0 {
            return None;
        }
        let mut all = LinearYield::EMPTY;
        for (i, &n) in owed.iter().enumerate().filter(|&(_, &n)| n > 0) {
            let ty = u8::try_from(i.min(5)).ok()?;
            all.push(unit::word(unit::key(0, ty, unit::GENERIC), n))?;
        }
        (all.total > 0).then_some(all)
    }
}
