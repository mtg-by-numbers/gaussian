//! An additional cost of a cast that taps permanents of the caster's choice ("tap four untapped creatures and/or
//! lands"), for `CanonSession`. The engine taps them before its mana window and lists every one that leaves the mana
//! payable. The rules activate mana abilities first (CR 601.2g) and pay costs after (CR 601.2h), so the contract
//! (`canon.rs` grain rule 3) lists the permanents that the canonical payment does not tap.

use gx_core::control::{
    Ctx, Decision, Env, FrameKind, Outcome, StepError, Topic, apply, cast, frame_at,
};
use gx_core::legal;
use gx_oracle::canon::unpack;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::zone::status;
use gx_view::ce::part::Program;

use super::super::ManaPlan;
use super::CanonSession;
use crate::canon_adapter::St;
use crate::canon_state::{CountingRng, Saved};

/// The most permanents such a cost takes that the trial follows.
const MOST: usize = 16;

impl<P: Program> CanonSession<'_, P> {
    /// Takes the permanents the payment of the cast will tap for mana out of the options of `d`, a pick of such a
    /// cost. The listing position to answer, unposed, when every one left is needed. Nothing changes for any other
    /// decision, or where too few would be left: the engine's own list stands.
    pub(super) fn tap_cost_options(&mut self, d: &Decision) -> Option<u16> {
        let (owed, planned) = self.mana_before_taps(d)?;
        let free = |code: u64| !planned.contains(&unpack(code).a);
        let left = self.cands.iter().filter(|c| free(c.code)).count();
        if left < owed {
            return None;
        }
        self.cands.retain(|c| free(c.code));
        (left == owed).then(|| {
            self.elided += 1;
            self.cands[0].native_idx
        })
    }

    /// How many permanents the cost still takes, and the refs of the sources the canonical payment activates when it
    /// is made first: on the live game, put back after, the picks are made to reach the mana window, and the
    /// permanents they tapped are untapped again before the payment is planned.
    fn mana_before_taps(&mut self, d: &Decision) -> Option<(usize, Vec<u16>)> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        if d.topic != Topic::Permanent || f.kind != FrameKind::Cast || f.pc != cast::stage::COSTS {
            return None;
        }
        let before: Vec<bool> = r
            .slots
            .iter()
            .map(|s| s.status & status::TAPPED != 0)
            .collect();
        let saved = Saved::take(self.g, self.d, self.x);
        let plan = std::mem::replace(&mut self.mana_plan, ManaPlan::empty());
        let mut window = None;
        let mut at = *d;
        for n in 1..=MOST {
            match self.trial_pick(&at) {
                Ok(Outcome::Decision(next)) if (next.frame, next.topic) == (d.frame, d.topic) => {
                    at = next;
                }
                Ok(Outcome::Decision(next))
                    if (next.frame, next.topic) == (d.frame, Topic::Mana) =>
                {
                    window = Some((n, next));
                    break;
                }
                _ => break,
            }
        }
        let found = window.and_then(|(n, w)| {
            let slots = EmitStore::regions(self.g).slots;
            let mut untapped = false;
            for (s, _) in slots.iter_mut().zip(&before).filter(|(_, was)| !**was) {
                untapped |= s.status & status::TAPPED != 0;
                s.status &= !status::TAPPED;
            }
            let mut buf = [0u32; 1024];
            let listed = self.all_codes(&w, &mut buf);
            (untapped && self.compute_mana_plan(&w, &buf[..listed]).is_ok()).then(|| {
                let p = &self.mana_plan;
                (n, p.refs[..usize::from(p.len)].to_vec())
            })
        });
        saved.restore(self.g, self.d, self.x);
        self.mana_plan = plan;
        found
    }

    fn trial_pick(&mut self, d: &Decision) -> Result<Outcome, StepError> {
        let mut rng = CountingRng::new(0);
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        apply::<NoJournal, (), St, CountingRng>(self.g, self.d, &mut (), &mut env, d.tag, 0)
    }

    /// Every code the store lists for `d` now, whatever it listed when `d` was posed.
    fn all_codes(&mut self, d: &Decision, out: &mut [u32; 1024]) -> usize {
        let mut rng = CountingRng::new(0);
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let mut sink = legal::Sink::all(out);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        (sink.count() as usize).min(1024)
    }
}
