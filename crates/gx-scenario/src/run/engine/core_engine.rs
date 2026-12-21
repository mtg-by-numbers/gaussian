//! `CoreEngine`'s `Engine` impl. Each call runs inside
//! `gx_state::mutant::with`, so a registered engine point (`Mutation::engine_point`,
//! docs/hld/16-scenarios.md, "Engine points") is on for that call only, and a
//! wrong engine without one turns on `WRONG_ENGINE` (`Mutation::switch`).

use super::*;
use gx_state::event::verify::PatchRefs;

impl CoreEngine {
    /// This engine, with every run's event trace written under `dir` (`gx_log::trace`;
    /// the layout is `GX_TRACE_DIR`'s).
    pub fn tracing(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.trace_dir = Some(dir.into());
        self
    }

    fn check_counts(&mut self) {
        if let Some(Err(c)) = each!(self, g => Some(g.g.ce_counts()), None) {
            panic!("ce_clock and ce_watch disagree with the records: recount {c:?}");
        }
        if let Some(Err(c)) = each!(self, g => Some(g.g.damaged()), None) {
            panic!("damaged disagrees with the slots: recount {c}");
        }
        if let Some(Err(e)) = each!(self, g => Some(g.g.check_patches()), None) {
            panic!("patch pool refs disagree with holders: {e:?}");
        }
    }
}

impl Engine for CoreEngine {
    fn setup(&mut self, sc: &Scenario) -> Result<(), Lined<Refusal>> {
        gx_state::mutant::with(self.mutation.switch(), || {
            self.game = None;
            let seed = self.rng_fallback;
            let t = trace::Trace::open(sc, self.mutation, self.trace_dir.as_deref());
            self.game = Some(if sc.seats as usize <= n2::N {
                Either::N2(Game::setup_with_rng(sc, self.mutation, seed, t)?)
            } else if sc.seats as usize <= n4::N {
                Either::N4(Game::setup_with_rng(sc, self.mutation, seed, t)?)
            } else {
                Either::N8(Game::setup_with_rng(sc, self.mutation, seed, t)?)
            });
            Ok(())
        })
    }
    fn tape(&mut self, entry: &TapeEntry) -> Result<(), Refusal> {
        gx_state::mutant::with(
            self.mutation.switch(),
            || each!(self, g => g.tape(entry), Err(refused("no game"))),
        )
    }
    fn apply(&mut self, action: &Action) -> Result<u32, Refusal> {
        gx_state::mutant::with(self.mutation.switch(), || {
            each!(self, g => g.rebind_commanders(), ());
            each!(self, g => g.log.trace.action(action), ());
            let r = if action.verb != Verb::Op {
                each!(self, g => g.decide(action), Err(refused("no game")))
            } else {
                each!(self, g => g.op(action), Err(refused("no game")))
            };
            // A mutant writes records and slots outside `emit`: its live-duration
            // and damaged counts are recounted, so it stays wrong only in the
            // way it means to be (D-P3).
            if self.mutation != Mutation::None {
                each!(self, g => { g.g.recount_ce(); g.g.recount_damaged(); }, ());
            }
            let n = r?;
            // A concession that waited for a cast to close is asked again.
            each!(self, g => g.leave_deferred(), Ok(()))?;
            if n > 0 && self.mutation == Mutation::None {
                each!(self, g => seatview::check(g).map_err(refused), Ok(()))?;
            }
            // Every transition of the real engine keeps counts equal to a
            // recount (06 "Durations", D-P3; 11 "Patch lifetime").
            if self.mutation == Mutation::None {
                self.check_counts();
            }
            Ok(n)
        })
    }
    fn observe(&mut self, expect: &Expect) -> Observed {
        gx_state::mutant::with(self.mutation.switch(), || {
            each!(self, g => g.rebind_commanders(), ());
            each!(self, g => g.expect(expect), Observed::Unknown)
        })
    }
    fn label(&self) -> String {
        match self.mutation {
            Mutation::None => String::from("real"),
            m => format!("{m}"),
        }
    }
    fn ended(&mut self, how: &'static str) {
        each!(self, g => g.log.trace.end(how), ());
    }
    fn open_decision(&mut self) -> Option<String> {
        gx_state::mutant::with(self.mutation.switch(), || {
            // An optional `op` held at its choice is open (`may`).
            if let Some(m) = each!(self, g => g.may, None) {
                return Some(format!("p{} choose", m.seat + 1));
            }
            // With no frame on the stack (a written position no decision verb
            // entered), nothing is open, and nothing is stepped.
            let depth = each!(self, g => g.g.regions().control.depth, 0);
            if depth == 0 {
                return None;
            }
            let d = each!(self, g => g.pending().ok().flatten(), None)?;
            (d.kind != gx_core::control::DecisionKind::Priority)
                .then(|| format!("p{} {}", d.answerer + 1, observe::kind_name(d.kind)))
        })
    }
}
