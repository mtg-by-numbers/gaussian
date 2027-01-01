//! `gx-core::control::again`: a question that nobody answers, asked for ever.
//!
//! A `Choose` frame ends with no decision when its chooser left the game or nothing is left to
//! choose (CR 800.4a, 101.3), and the frame below goes on. A routine that asks until it has an
//! answer would then never end, and nor would `control::step`. [`Again`] sees that the game comes
//! back to the same state and names it: [`StepError::SameQuestion`]. A routine that gets there is
//! wrong; this keeps it from hanging.
//!
//! The same state is: the same bytes of the whole control stack (the routine's op, its registers
//! and its sets are among them), and no event since that wrote anything but the control stack (the
//! sum of the other facets' generations, which only grow). What follows is then the same again, for
//! ever. A card that moved, a counter, a life total: each makes it another state, and the count
//! starts anew. No legal game gets here: the counts live in one `control::step`, which returns at
//! each decision that is posed, so an action that a player repeats or declines is never counted.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).
//!
//! Cost: one count for each `Choose` frame that ends unasked; from the 64th in one
//! `control::step`, one read of the control stack each.

use gx_state::event::{EmitDerived, facet};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, StepError};

/// How many frames may end unasked in one step before their stacks are compared.
const FREE: u32 = 64;

/// How often the same state may come back. Once is proof; the rest is for caution.
const MOST: u32 = 64;

/// Every facet but the control stack's own.
const BOARD: u64 = facet::ALL & !facet::CONTROL;

/// The `Choose` frames of one `control::step` that ended with no decision.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Again {
    /// How many there were.
    n: u32,
    /// The state after one of them, by its hash. It is taken anew at each power of two, so a round
    /// of any length is found.
    mark: u64,
    /// How often that state came back.
    same: u32,
}

impl Again {
    /// A `Choose` frame ended with no decision.
    #[inline]
    pub(super) fn passed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<(), StepError> {
        self.n = self.n.saturating_add(1);
        if self.n < FREE {
            return Ok(());
        }
        let d = cx.d.regions();
        let moved = (0..u64::BITS as usize)
            .filter(|bit| BOARD >> bit & 1 != 0)
            .fold(0u32, |sum, bit| sum.wrapping_add(d.generation(bit)));
        let r = cx.g.regions();
        let used = usize::from(r.control.used);
        let top = r.control.top;
        if self.seen(hash(moved, r.frames.get(..used).unwrap_or(&[]))) {
            return Err(StepError::SameQuestion(top));
        }
        Ok(())
    }

    /// Notes the state `h`; whether it came back too often.
    #[cold]
    fn seen(&mut self, h: u64) -> bool {
        if h == self.mark {
            self.same += 1;
        } else if self.n.is_power_of_two() {
            (self.mark, self.same) = (h, 0);
        }
        self.same > MOST
    }
}

/// FNV-1a over `moved` and the bytes `b`.
fn hash(moved: u32, b: &[u8]) -> u64 {
    let start = 0xcbf2_9ce4_8422_2325;
    moved.to_le_bytes().iter().chain(b).fold(start, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many of `n` stacks, `of(i)` each, pass before one is refused.
    fn passed(n: u32, of: impl Fn(u32) -> u64) -> Option<u32> {
        let mut a = Again::default();
        (0..n).find(|&i| {
            a.n += 1;
            a.seen(of(i))
        })
    }

    #[test]
    fn a_round_of_any_length_is_found_and_a_state_that_moves_on_is_not() {
        assert!(passed(20_000, |_| 7).is_some());
        assert!(passed(100_000, |i| u64::from(i % 5) + 1).is_some());
        assert_eq!(passed(100_000, |i| u64::from(i) + 1), None);
    }

    /// The same stack for ever, with something written on the board each time or now and then.
    #[test]
    fn a_board_that_changed_is_another_state() {
        assert_ne!(hash(1, b"stack"), hash(2, b"stack"));
        assert_eq!(passed(100_000, |i| hash(i, b"stack")), None);
        assert_eq!(passed(100_000, |i| hash(i / 32, b"stack")), None);
        assert!(passed(100_000, |_| hash(1, b"stack")).is_some());
    }
}
