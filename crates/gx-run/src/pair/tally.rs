//! What a run counts beside the scores: the turn cap, the engine's allocations
//! in every apply, the games that hit a capacity stall, and the one-line
//! summary of them (`pair --summary`, issue #5091).
//!
//! A game counts on the thread that plays it:
//! [`stalled`] and [`allocated`] add to that thread's game, [`done`] closes
//! it into the run's totals.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// How the games ended, in [`End`] order, and the totals beside them.
static ENDS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static CAPACITY_GAMES: AtomicU64 = AtomicU64::new(0);
static ALLOC_TOTAL: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// This thread's game so far: capacity stalls, allocations.
    static GAME: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

/// How a game ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The game reached its end (CR 104.1).
    Ended,
    /// Still posing decisions at `--cap`.
    DecisionCap,
    /// Past turn `--turns`.
    TurnCap,
    /// A capacity stall (D6, D9): a counted stop, not a failure.
    Stalled,
    /// An engine error: an `apply` error that is no capacity stall, or a
    /// `Halt`. A defect, and the run fails.
    Failed,
}

/// Clears the totals.
pub fn reset() {
    ENDS.iter().for_each(|e| e.store(0, Relaxed));
    CAPACITY_GAMES.store(0, Relaxed);
    ALLOC_TOTAL.store(0, Relaxed);
}

/// `n` capacity stalls the engine counted in a step of this thread's game.
pub fn stalled(n: u32) {
    GAME.with(|g| g.set((g.get().0.saturating_add(n), g.get().1)));
}

/// `n` allocations the engine made in one apply of this thread's game.
pub fn allocated(n: u32) {
    GAME.with(|g| g.set((g.get().0, g.get().1.saturating_add(n))));
}

/// This thread's game ended as `end`: into the totals.
pub fn done(end: End) {
    let (stalls, allocs) = GAME.with(|g| g.replace((0, 0)));
    ENDS[end as usize].fetch_add(1, Relaxed);
    CAPACITY_GAMES.fetch_add(u64::from(stalls > 0), Relaxed);
    ALLOC_TOTAL.fetch_add(u64::from(allocs), Relaxed);
}

/// The one-line JSON summary of the run's games.
///
/// `stalled` is the games `pair`'s document counts as stalled (a capacity
/// stall, an error or a halt); `engine_errors` those that ended in an error or
/// a halt; `capacity_stalled` the games in which the engine counted a capacity
/// stall (D6, D9); `allocs` the allocations the armed applies saw (0 unless
/// `--count-allocs`).
pub fn summary() -> String {
    let n = |i: usize| ENDS[i].load(Relaxed);
    let games: u64 = (0..5).map(n).sum();
    format!(
        "{{\"games\":{games},\"ended\":{},\"deccap\":{},\"turncap\":{},\"stalled\":{},\"engine_errors\":{},\"capacity_stalled\":{},\"allocs\":{}}}",
        n(End::Ended as usize),
        n(End::DecisionCap as usize),
        n(End::TurnCap as usize),
        n(End::Stalled as usize) + n(End::Failed as usize),
        n(End::Failed as usize),
        CAPACITY_GAMES.load(Relaxed),
        ALLOC_TOTAL.load(Relaxed),
    )
}

/// Records the `left` bit of every seat that newly showed it, at this many
/// decisions applied.
pub(super) fn note_left(
    g: &super::game::St,
    decisions: u64,
    at: &mut [Option<u64>; super::game::N],
) {
    let mask = g.header.seat_fields[super::game::LEFT];
    for (s, slot) in at.iter_mut().enumerate() {
        if mask & (1 << s) != 0 && slot.is_none() {
            *slot = Some(decisions);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test: the totals are process-wide.
    #[test]
    fn a_game_closes_into_the_summary() {
        reset();
        stalled(2);
        allocated(5);
        done(End::TurnCap);
        done(End::Ended);
        assert_eq!(
            summary(),
            "{\"games\":2,\"ended\":1,\"deccap\":0,\"turncap\":1,\"stalled\":0,\"engine_errors\":0,\"capacity_stalled\":1,\"allocs\":5}"
        );
        reset();
        assert!(summary().starts_with("{\"games\":0,"));
    }
}
