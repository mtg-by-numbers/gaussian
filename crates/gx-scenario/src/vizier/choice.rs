//! `gx-scenario::vizier::choice`: the corpus's numbered and boolean answers
//! translated to the engine's own numbering for the pending `Choose`
//! decision. A fixture counts options from 1 (a colour W..G, a mode, a
//! replacement), names an option list's first arm `true`, and counts riot's
//! counters; `gx-core` counts from 0 (CR 105.1, 700.2a, 616.1, 702.136a).

use super::Driver;
use super::drive::word_arg;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::PendingChoice;
use gx_oracle::vizier::Refusal;

/// How an integer answer maps onto the pending decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Numbering {
    /// The fixture's ordinal is 1-based; the engine's index is one less.
    OneBased,
    /// Riot: the fixture counts `+1/+1` counters, the engine's `0` is the
    /// counter and `1` is haste.
    Counters,
    /// The number goes through as written.
    Verbatim,
}

fn numbering(p: &PendingChoice) -> Numbering {
    use crate::run::engine::ckind::{COLOUR, WORD};
    if p.ckind == Some(COLOUR) || p.topic == "replacement" || (p.topic == "announce" && p.mode) {
        Numbering::OneBased
    } else if p.ckind == Some(WORD) && p.choices == [0, 1] {
        Numbering::Counters
    } else {
        Numbering::Verbatim
    }
}

/// The engine's answer to a fixture's `true`/`false` at an option list: the
/// first arm is `true`, the second `false` (`ChooseOne`, CR 608.2d).
/// Whether the decision is an object pick list (not a yes/no or an option).
fn is_pick_list(p: &PendingChoice) -> bool {
    matches!(p.topic, "permanent" | "hand" | "library")
}

fn option_answer(p: &PendingChoice, word: &str) -> Option<i64> {
    if p.ckind != Some(crate::run::engine::ckind::OPTION) {
        return None;
    }
    match word {
        w if w.eq_ignore_ascii_case("true") => Some(0),
        w if w.eq_ignore_ascii_case("false") => Some(1),
        _ => None,
    }
}

impl Driver<'_> {
    fn pending_choice(&mut self) -> Result<Option<PendingChoice>, Refusal> {
        match self.eng.pending_choice() {
            Some(Ok(p)) => Ok(Some(p)),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Ok(None),
        }
    }

    /// `choose for $x choice 0 = N` (CR 105.1, 616.1, 700.2a, 702.136a).
    pub(super) fn choose_number(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        let Some(p) = self.pending_choice()? else {
            return self.apply(by, Verb::Choose, vec![Arg::Int(n)]);
        };
        match numbering(&p) {
            Numbering::OneBased => self.apply(by, Verb::Choose, vec![Arg::Int(n - 1)]),
            Numbering::Verbatim => self.apply(by, Verb::Choose, vec![Arg::Int(n)]),
            Numbering::Counters => self.riot_counters(by, n),
        }
    }

    /// Answers each pending riot choice in turn: the first `n` take the
    /// counter, the rest haste (CR 702.136a).
    fn riot_counters(&mut self, by: usize, mut n: i64) -> Result<(), Refusal> {
        loop {
            let answer = if n > 0 { 0 } else { 1 };
            n -= 1;
            self.apply(by, Verb::Choose, vec![Arg::Int(answer)])?;
            let more = self
                .pending_choice()?
                .is_some_and(|p| numbering(&p) == Numbering::Counters);
            if !more {
                return Ok(());
            }
        }
    }

    /// `choose for $x choice 0 = <word>`.
    pub(super) fn choose_word(&mut self, by: usize, word: &str) -> Result<(), Refusal> {
        if let Some(p) = self.pending_choice()? {
            if let Some(i) = option_answer(&p, word) {
                return self.apply(by, Verb::Choose, vec![Arg::Int(i)]);
            }
            // An optional pick ("you may discard a card") is one pick list
            // with `DONE`: `false` is `DONE`, `true` leaves the pick to the
            // fixture's next answer (CR 608.2d).
            if p.done && is_pick_list(&p) {
                if word.eq_ignore_ascii_case("false") {
                    return self.apply(by, Verb::Choose, vec![Arg::Word("done".into())]);
                }
                if word.eq_ignore_ascii_case("true") {
                    return Ok(());
                }
            }
        }
        self.apply(by, Verb::Choose, vec![word_arg(word)])
    }

    /// Whether the fixture names `handle`, the decision's own source, at a
    /// pick list that offers `DONE`: the sentinel of "put none" (a surveil
    /// keeping every card, CR 701.25a) answers `DONE`.
    pub(super) fn unlisted_for_done(&mut self, handle: &str) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if !(p.done && is_pick_list(&p)) {
            return Ok(false);
        }
        match self.eng.is_decision_source(handle) {
            Some(Ok(source)) => Ok(source),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Ok(false),
        }
    }
}

/// The most cost picks one activation closes on its own.
const COST_PICKS_MAX: usize = 16;

impl Driver<'_> {
    /// Closes an activation's cost stage after the fixture's explicit picks:
    /// an open stage that offers `DONE` (a Crew's "any number of creatures",
    /// CR 702.122a) takes it; with no explicit pick, a stage whose one legal
    /// choice is a single object takes that object (CR 602.2b, 601.2h).
    pub(super) fn close_cost_stage(&mut self, by: usize, no_picks: bool) -> Result<(), Refusal> {
        for _ in 0..COST_PICKS_MAX {
            if !self.cost_stage_pending()? {
                return Ok(());
            }
            let Some(p) = self.pending_choice()? else {
                return Ok(());
            };
            let answer = match (no_picks, p.choices.as_slice()) {
                (false, _) if p.done => Arg::Word("done".into()),
                (true, [only]) => Arg::Int(i64::from(*only)),
                _ => return Ok(()),
            };
            self.apply(by, Verb::Choose, vec![answer])?;
        }
        Ok(())
    }
}

impl Driver<'_> {
    /// A commander's return is a state-based choice of `0` (leave it) or `1`
    /// (the command zone; CR 903.9a), which a fixture answers with an empty
    /// pick list or a list naming the commander. Answers it and returns
    /// `true` when that decision is pending.
    pub(super) fn answer_state_based(&mut self, by: usize, picked: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "statebased" || p.choices != [0, 1] {
            return Ok(false);
        }
        let answer = i64::from(picked > 0);
        self.apply(by, Verb::Choose, vec![Arg::Int(answer)])?;
        Ok(true)
    }
}
