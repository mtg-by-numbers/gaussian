//! Payments that only the extra mana of a tap makes possible (D-XPAR1;
//! CR 601.2g, 605.1b, 605.4a; `canon.rs` grain rule 2): a permanent may
//! add mana of its own each time another is tapped for some.
//!
//! The plan counts what each ability itself adds, and is made again after a tap
//! that made more (`canon_mana_again.rs`). Where no set pays that way but the
//! engine offers the payment, each source counts with all that one tap of it
//! adds now, read off a trial: the step is taken, the pool read, and the state
//! put back.

use gx_core::control::every_source;
use gx_core::control::{Ctx, Decision, Env, Outcome, StepError, apply, frame_at};
use gx_core::legal::Sink;
use gx_core::legal::operand::{Action, decode};
use gx_prog::spell::Ability;
use gx_state::event::{EmitStore, mana as unit};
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
        self.mana_plan.pays_for = Some(*d);
        // A plan is a whole payment, so it reads the sources too that the window lists only once
        // another step is made (a creature is tapped for mana before it is given up).
        let mut every = [0; 1024];
        let n = self.every_source(d, &mut every);
        let ends = |&&c: &&u32| matches!(decode(c), Action::Done | Action::Abandon);
        let listed = codes.len() - codes.iter().filter(ends).count();
        let every = every.get(..n).filter(|e| e.len() > listed);
        let plain = self.plan_in_budget(d, every.unwrap_or(codes));
        if plain != Err("best") || !self.book.has_mana_trigger() {
            return plain;
        }
        self.mana_plan.trial = Some(*d);
        let extra = self.plan_in_budget(d, codes);
        self.mana_plan.trial = None;
        extra
    }

    /// The sources of payment window `d` ([`every_source`]) in `out`: how many; 0 where they are
    /// not known.
    fn every_source(&mut self, d: &Decision, out: &mut [u32]) -> usize {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return 0;
        };
        let mut sink = Sink::all(out);
        let read = every_source(&mut cx, f, &mut sink);
        let n = sink.count() as usize;
        if read.is_ok() && n <= out.len() { n } else { 0 }
    }

    fn plan_in_budget(&mut self, d: &Decision, codes: &[u32]) -> Result<(), &'static str> {
        match self.plan_with(d, codes, false) {
            Err("life") => self.plan_with(d, codes, true),
            res => res,
        }
    }

    /// What action `code` of the payment window adds with the triggers it
    /// sets off, when a trial is asked for; else `own`, what it adds itself.
    /// A trial that makes no more, or mana the payment does not admit, is `own`.
    pub(super) fn with_extra(
        &mut self,
        code: u32,
        own: Option<LinearYield>,
        admit: u128,
    ) -> Option<LinearYield> {
        let (Some(d), Some(y)) = (self.mana_plan.trial, own) else {
            return own;
        };
        let before = gx_core::mana::pool(self.g, d.seat);
        let (done, all) = self.try_source(&d, code, admit)?;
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

    /// What action `code` of payment window `d` adds to the pool, on a copy of the game, and what the copy asks next. The
    /// mana that `admit` does not admit is left out.
    fn try_source(
        &mut self,
        d: &Decision,
        code: u32,
        admit: u128,
    ) -> Option<(Result<Outcome, StepError>, LinearYield)> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(d, &mut buf);
        let idx = u16::try_from(buf[..n].iter().position(|&c| c == code)?).ok()?;
        let start_pc = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, d.frame).map(|f| f.pc)
        };
        let before = gx_core::mana::pool(self.g, d.seat);
        let saved = crate::canon_state::Saved::take(self.g, self.d, self.x);
        let done = {
            let mut rng = CountingRng::new(0);
            let mut env = Env::new(&mut rng, self.book, &mut *self.x);
            apply::<NoJournal, (), St, CountingRng>(self.g, self.d, &mut (), &mut env, d.tag, idx)
        };
        let left_window = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, d.frame).map(|f| f.pc) != start_pc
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
        // What was paid for is done, or asks for the rest of its cost: the pool holds only what was left over of what
        // the entry added (CR 601.2h).
        if done.is_ok()
            && left_window
            && let Some(paid) = self.paid_by(d, &before, admit)
        {
            for w in paid.words {
                all.push(w)?;
            }
        }
        Some((done, all))
    }

    /// The mana ability `ab`, action `code` of the window, makes where its amount is none this planner reads off its ops
    /// ("an amount of {G} equal to this creature's power"), read off a copy of the game that activates it (CR 605.3b).
    pub(super) fn tried_yield(
        &mut self,
        code: u32,
        ab: &Ability<'_>,
        admit: u128,
    ) -> Option<LinearYield> {
        let d = self.mana_plan.window?;
        if !ab.effect.targets.is_empty() {
            return None;
        }
        let (done, all) = self.try_source(&d, code, admit)?;
        (done.is_ok() && all.total > 0).then_some(all)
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
