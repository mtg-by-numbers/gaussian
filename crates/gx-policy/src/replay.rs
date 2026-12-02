//! `Replay`: answers from a caller's slice.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).

use gx_encode::{Pending, SeatView};

use crate::{Ctx, Info, Policy, Tier};

/// Answers from a slice in order, for a repro or for differencing the cost
/// of one decision. Past the end it answers 0 and [`Replay::ran_out`] says
/// so. Not in the registry: it needs a slice.
#[derive(Clone, Debug)]
pub struct Replay<'a> {
    answers: &'a [u16],
    cursor: usize,
    ran_out: bool,
}

/// `replay`'s description.
pub static INFO: Info = Info {
    name: "replay",
    tier: Tier::Baseline,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: 16,
};

impl<'a> Replay<'a> {
    /// A replay of `answers`, from the first.
    pub fn new(answers: &'a [u16]) -> Self {
        Replay {
            answers,
            cursor: 0,
            ran_out: false,
        }
    }

    /// Whether a decision came after the last answer.
    pub fn ran_out(&self) -> bool {
        self.ran_out
    }

    /// How many answers were given from the slice.
    pub fn used(&self) -> usize {
        self.cursor
    }
}

impl Policy for Replay<'_> {
    fn info(&self) -> &'static Info {
        &INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.cursor = 0;
        self.ran_out = false;
    }
    fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, _cx: &Ctx) -> u16 {
        match self.answers.get(self.cursor) {
            Some(&a) => {
                self.cursor += 1;
                a
            }
            None => {
                self.ran_out = true;
                0
            }
        }
    }
}
