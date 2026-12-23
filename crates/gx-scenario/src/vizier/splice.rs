//! `gx-scenario::vizier::splice`: the cards a case splices onto a spell
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! The suite writes `payment splice $card` among the payment's steps, some
//! after the targets; the engine asks as the cast begins (CR 601.2b). Both
//! are announced before anything is paid, so the driver reads ahead and
//! answers the engine's question at once.

use super::Driver;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Payment};

impl Driver<'_> {
    /// Right after `by` started the cast at action `at`: reveals each card the
    /// case splices, in the case's order, then ends the picks (CR 702.47a-b).
    /// A card the engine does not offer is illegal; with no splice question at
    /// all, its own `payment splice` is.
    pub(super) fn answer_splices(&mut self, at: usize, by: usize) -> Result<(), Refusal> {
        let named = splices(&self.case.actions, at, by);
        for (i, card) in &named {
            if !self.splice_asked()? {
                return Ok(());
            }
            let card = self.handle(card)?;
            self.apply(by, Verb::Choose, vec![card])?;
            self.spliced.push(*i);
        }
        if !self.splice_asked()? {
            return Ok(());
        }
        // A case that splices nothing declines here.
        if self.pending_choice()?.is_some_and(|p| p.done) {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        // Two or more cards: their order, the case's own (CR 702.47b). The
        // last is not asked.
        for (_, card) in &named {
            if !self.splice_asked()? {
                break;
            }
            let card = self.handle(card)?;
            self.apply(by, Verb::Choose, vec![card])?;
        }
        Ok(())
    }

    /// Whether the case only says again, after its `payment splice`, a target it
    /// chose before it: the suite announces the targets anew with the spliced
    /// text, the engine once (CR 601.2b-c, 702.47a).
    pub(super) fn said_before_splice(&self, at: usize, a: &Act) -> bool {
        let Some(&splice) = self.spliced.last().filter(|&&i| i < at) else {
            return false;
        };
        if !self.begun || !matches!(a, Act::Choose { .. } | Act::ChooseMany { .. }) {
            return false;
        }
        let acts = &self.case.actions;
        let begun = acts[..splice]
            .iter()
            .rposition(|b| matches!(b, Act::BeginCast { .. }));
        let count = |r: core::ops::Range<usize>| acts[r].iter().filter(|b| *b == a).count();
        begun.is_some_and(|b| count(b..splice) > count(splice..at))
    }

    fn splice_asked(&mut self) -> Result<bool, Refusal> {
        Ok(self.pending_choice()?.is_some_and(|p| p.splice))
    }

    /// The `payment splice` at action `at`: nothing is left to do when the
    /// begun cast took its card (CR 702.47a).
    pub(super) fn spliced_at(&mut self, at: usize) -> Result<(), Refusal> {
        if self.spliced.contains(&at) {
            Ok(())
        } else {
            Err(Refusal::illegal("no splice is offered for that card"))
        }
    }
}

/// The `payment splice` steps of the cast `by` began at `at`, as (action
/// index, card): those before the cast's payment ends or another action.
fn splices(actions: &[Act], at: usize, by: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, a) in actions.iter().enumerate().skip(at + 1) {
        match a {
            Act::Checkpoint
            | Act::AssertReplay
            | Act::Choose { .. }
            | Act::ChooseMany { .. }
            | Act::ChooseNumber { .. }
            | Act::ChooseWord { .. } => {}
            Act::Payment { by: p, kind } if *p == by => match kind {
                Payment::Splice(card) => out.push((i, card.clone())),
                Payment::Auto | Payment::Commit | Payment::Cancel => break,
                _ => {}
            },
            _ => break,
        }
    }
    out
}
