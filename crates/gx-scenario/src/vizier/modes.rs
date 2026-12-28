//! `gx-scenario::vizier::modes`: the modes of a spell that may choose one more
//! than once ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Verb};
use gx_oracle::vizier::Refusal;

/// The engine's modes that are mode `n` (from 1) of the card, when bit `m` of
/// `copies` marks mode `m` as a further copy of the one before it.
fn run_of(n: u32, copies: u32) -> core::ops::Range<u32> {
    let mut starts = (0..u32::BITS).filter(|&m| copies & 1 << m == 0);
    let first = starts.nth(n.saturating_sub(1) as usize);
    let first = first.unwrap_or(u32::BITS);
    first..starts.next().unwrap_or(u32::BITS)
}

impl Driver<'_> {
    pub(super) fn mode_copies(&mut self) -> Result<u32, Refusal> {
        self.eng
            .mode_copies()
            .map_err(|e| Refusal::fault(format!("reading the modes: {e}")))
    }

    /// [`Self::pick_mode`] at the mode question that is open.
    pub(super) fn pick_open_mode(&mut self, by: usize, n: u32) -> Result<(), Refusal> {
        let copies = self.mode_copies()?;
        self.pick_mode(by, n, copies)
    }

    /// Picks the modes of one list, which the engine asks one after another (CR 601.2b, 603.3c, 700.2): a
    /// list that ends early is not completed by a guess, and one mode more is not the answer to what comes next.
    pub(super) fn pick_modes(&mut self, by: usize, modes: &[u32]) -> Result<(), Refusal> {
        let copies = self.mode_copies()?;
        for &n in modes {
            if !self.pending_choice()?.is_some_and(|p| p.mode) {
                return Err(Refusal::illegal("too many modes"));
            }
            self.pick_mode(by, n, copies)?;
        }
        match self.pending_choice()? {
            Some(p) if p.mode && p.done => {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])
            }
            Some(p) if p.mode && !self.next_chooses(by) => Err(Refusal::illegal("too few modes")),
            _ => Ok(()),
        }
    }

    /// Picks printed mode `n`: the copy of it the engine offers now (CR 700.2d).
    pub(super) fn pick_mode(&mut self, by: usize, n: u32, copies: u32) -> Result<(), Refusal> {
        let mut code = i64::from(n) - 1;
        if copies != 0 {
            let run = run_of(n, copies);
            let offered = self
                .pending_choice()?
                .and_then(|p| p.choices.into_iter().find(|c| run.contains(c)));
            code = i64::from(offered.ok_or_else(|| Refusal::illegal("mode not on offer"))?);
        }
        self.apply(by, Verb::Choose, vec![Arg::Int(code)])
    }
}

#[cfg(test)]
mod tests {
    use super::run_of;

    #[test]
    fn a_mode_written_as_copies_is_one_printed_mode() {
        // Five of the first, two of the second, one of the third.
        let copies = 0b0101_1110;
        assert_eq!(run_of(1, copies), 0..5);
        assert_eq!(run_of(2, copies), 5..7);
        assert_eq!(run_of(3, copies), 7..8);
        assert_eq!(run_of(2, 0), 1..2);
    }
}
