//! `CoreEngine`'s `Engine` impl. Each call runs inside
//! `gx_state::mutant::with`, so a registered engine point (`Mutation::engine_point`,
//! docs/hld/16-scenarios.md, "Engine points") is on for that call only, and a
//! wrong engine without one turns on `WRONG_ENGINE` (`Mutation::switch`).

use super::*;
use gx_state::event::verify::PatchRefs;

impl CoreEngine {
    /// Takes the engine's own pick where a payment asks which mana is spent (CR 118.3a) and the
    /// scenario says nothing about it: its next line neither names a number nor is about the decision.
    pub(crate) fn spend_or_refuse(&mut self) -> Result<(), Refusal> {
        each!(self, g => {
            if !g.spend_asked()? {
                return Ok(());
            }
            let by = g.pending()?.map_or(0, |d| d.answerer);
            g.spend_as_the_engine(by).map(|_| ())
        }, Ok(()))
    }

    /// [`Self::spend_or_refuse`] where the next step refuses what this does.
    pub(crate) fn spend_unasked(&mut self) {
        let _: Result<(), Refusal> = self.spend_or_refuse();
    }

    /// [`Self::spend_or_refuse`] before a line of a scenario: a refusal is an error of that line. A wrong
    /// engine goes on, so that an `[expect]` fact shows what it gets wrong.
    fn spend_before_a_line(&mut self) -> Result<(), Refusal> {
        let r = self.spend_or_refuse();
        if self.mutation == Mutation::None {
            r
        } else {
            Ok(())
        }
    }

    /// Saves and loads the game where a test asks for it ([`crate::run::reloads`]).
    fn reload(&mut self) {
        #[cfg(debug_assertions)]
        each!(self, g => reload::check(g), ());
    }

    /// Whether a payment asks which mana of the pool is spent (CR 118.3a).
    pub(crate) fn spend_open(&mut self) -> Option<Result<bool, Refusal>> {
        Some(each!(self, g => g.spend_asked(), return None))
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
            self.game = Some(if sc.seats as usize <= n2::N {
                Either::N2(Game::setup_with_rng(sc, self.mutation, seed)?)
            } else if sc.seats as usize <= n4::N {
                Either::N4(Game::setup_with_rng(sc, self.mutation, seed)?)
            } else {
                Either::N8(Game::setup_with_rng(sc, self.mutation, seed)?)
            });
            self.reload();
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
            let number = matches!(action.args.first(), Some(Arg::Int(_)));
            if action.verb != Verb::Choose || !number {
                self.spend_before_a_line()?;
            }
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
            each!(self, g => g.note_acts(), ());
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
            self.reload();
            Ok(n)
        })
    }
    fn observe(&mut self, expect: &Expect) -> Observed {
        gx_state::mutant::with(self.mutation.switch(), || {
            each!(self, g => g.rebind_commanders(), ());
            let asks = matches!(
                expect,
                Expect::Decision(..) | Expect::NoDecision | Expect::Offered(_, Verb::Choose, _)
            );
            if !asks && let Err(e) = self.spend_before_a_line() {
                return Observed::Broken(format!("the payment before it: {e:?}"));
            }
            each!(self, g => g.expect(expect), Observed::Unknown)
        })
    }
    fn label(&self) -> String {
        match self.mutation {
            Mutation::None => String::from("real"),
            m => format!("{m}"),
        }
    }
    fn acted(&self, defs: usize) -> Vec<(usize, Vec<String>)> {
        CoreEngine::acted(self, defs)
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
            if let Err(e) = self.spend_before_a_line() {
                return Some(format!("payment ({e:?})"));
            }
            let d = each!(self, g => g.pending().ok().flatten(), None)?;
            (d.kind != gx_core::control::DecisionKind::Priority)
                .then(|| format!("p{} {}", d.answerer + 1, observe::kind_name(d.kind)))
        })
    }
}
