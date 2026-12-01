//! Small helpers of the SBA pass: the staged row buffer and the check predicates.

use gx_view::sba_cand::{SEAT_CHECKS, obj};

use super::super::StepError;
use super::LOSSES;
use gx_state::event::Event;

/// Whether check `c`'s action leaves its object where it is (704.5n,
/// 704.5p, 704.5q): staged before every move.
pub(super) fn stays(c: usize) -> bool {
    matches!(c, obj::COUNTERS | obj::EQUIPMENT | obj::UNATTACHABLE)
}

/// The staged batch being filled.
pub(super) struct Rows<'a> {
    pub(super) out: &'a mut [Event],
    pub(super) n: usize,
}

impl Rows<'_> {
    pub(super) fn push(&mut self, ev: Event) -> Result<(), StepError> {
        *self
            .out
            .get_mut(self.n)
            .ok_or(StepError::Stall(full(self.n)))? = ev;
        self.n += 1;
        Ok(())
    }
}

pub(super) fn word_has(set: &[u64], i: usize) -> bool {
    set.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

/// Whether check `c` acts on an object that is not on the battlefield
/// (a token or copy elsewhere, a commander awaiting its return).
pub(super) fn from_elsewhere(c: usize) -> bool {
    matches!(c, obj::TOKEN_GONE | obj::COPY_GONE | obj::COMMANDER_RETURN)
}

fn full(n: usize) -> gx_state::journal::CapacityExceeded {
    gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Record,
        need: n as u32 + 1,
        free: n as u32,
    }
}

/// The seats that lose in this pass (704.5a, 704.5b, 704.5c, 704.6c).
pub(super) fn losers(seats: &[u8; SEAT_CHECKS]) -> u8 {
    LOSSES
        .iter()
        .fold(0u8, |m, &c| m | seats.get(c as usize).copied().unwrap_or(0))
}
