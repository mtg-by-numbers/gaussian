//! `gx-scenario::vizier::moot`: a colour choice still open at a case's end
//! that changes nothing, such as one for a permanent that has left
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::engine::Options;
use gx_oracle::vizier::Refusal;

/// The two answers compared: each takes another first option, then `DONE`.
fn answers(first: i64) -> [Arg; 2] {
    [Arg::Int(first), Arg::Word("done".into())]
}

impl Driver<'_> {
    /// Answers an open "one or more" choice when two fresh games, each
    /// answering it with another option, end in the same state; the case
    /// leaves such a choice out (CR 105.3, 608.2d). Any other stays open.
    pub(super) fn answer_moot_colours(&mut self) -> Result<(), Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(());
        };
        if p.options != Some(Options::SomeOf) || p.done || p.choices.len() < 2 {
            return Ok(());
        }
        let (a, b) = (i64::from(p.choices[0]), i64::from(p.choices[1]));
        let same = matches!(
            (self.state_after(a), self.state_after(b)),
            (Some(x), Some(y)) if x == y
        );
        if !same {
            return Ok(());
        }
        let Some((seat, _)) = self.read()?.decision else {
            return Ok(());
        };
        for answer in answers(a) {
            self.apply(usize::from(seat), Verb::Choose, vec![answer])?;
        }
        self.resolve(None, 0)
    }

    /// The state a fresh game reaches by the case's actions and then option
    /// `first` of the open choice; `None` when it cannot be driven or read.
    #[cold]
    #[inline(never)]
    fn state_after(&mut self, first: i64) -> Option<Vec<u8>> {
        let mut probe = Driver::new(self.case, self.salt).ok()?;
        for (i, a) in self.case.actions.iter().enumerate() {
            probe.act(i, a).ok()?;
        }
        let (seat, _) = probe.read().ok()?.decision?;
        for answer in answers(first) {
            probe
                .apply(usize::from(seat), Verb::Choose, vec![answer])
                .ok()?;
        }
        probe.resolve(None, 0).ok()?;
        probe.eng.state_blob()?.ok()
    }
}
