//! What a run counts beside the scores: the turn cap, the engine's allocations
//! in every apply, the games that hit a capacity stall, and the one-line
//! summary of them (`pair --summary`, issue #5091).
//!
//! A game counts on the thread that plays it:
//! [`stalled`], [`allocated`] and [`note_turn_choices`] add to that thread's
//! game, [`done`] closes it into the run's totals.

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use gx_policy::watch::Counts;

/// How the games ended, in [`End`] order, and the totals beside them.
static ENDS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static CAPACITY_GAMES: AtomicU64 = AtomicU64::new(0);
static ALLOC_TOTAL: AtomicU64 = AtomicU64::new(0);
/// The most real choices one turn of any game had (CR 733.3; report only).
static MAX_TURN_CHOICES: AtomicU64 = AtomicU64::new(0);

/// What the watch over every game counted, and the games with an undone action.
static WATCHED: Mutex<(Counts, u64)> = Mutex::new((
    Counts {
        actions: 0,
        undone: 0,
        repeat: 0,
        no_answer: 0,
    },
    0,
));

thread_local! {
    /// This thread's game so far: capacity stalls, allocations, the most
    /// real choices a turn had.
    static GAME: Cell<(u32, u32, u32)> = const { Cell::new((0, 0, 0)) };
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
    MAX_TURN_CHOICES.store(0, Relaxed);
    *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
}

/// Adds what the watch over one finished game counted.
pub fn watched(c: &Counts) {
    let mut w = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    w.0.add(c);
    w.1 += u64::from(c.undone > 0);
}

/// The one line every run prints about its games: what the watch counted, and
/// how many ended at a cap, in a stall or in an error.
pub fn watched_line() -> String {
    let n = |e: End| ENDS[e as usize].load(Relaxed);
    let (c, games) = *WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    format!(
        "pair: watched: {c}; games with an undone action {games}, ended by the decision cap {}, by the turn cap {}, stalled {}, in an engine error {}",
        n(End::DecisionCap),
        n(End::TurnCap),
        n(End::Stalled),
        n(End::Failed),
    )
}

/// `n` capacity stalls the engine counted in a step of this thread's game.
pub fn stalled(n: u32) {
    GAME.with(|g| g.set((g.get().0.saturating_add(n), g.get().1, g.get().2)));
}

/// `n` allocations the engine made in one apply of this thread's game.
pub fn allocated(n: u32) {
    GAME.with(|g| g.set((g.get().0, g.get().1.saturating_add(n), g.get().2)));
}

/// This thread's game ended as `end`: into the totals.
pub fn done(end: End) {
    let (stalls, allocs, turn) = GAME.with(|g| g.replace((0, 0, 0)));
    MAX_TURN_CHOICES.fetch_max(u64::from(turn), Relaxed);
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
        "{{\"games\":{games},\"ended\":{},\"deccap\":{},\"turncap\":{},\"stalled\":{},\"engine_errors\":{},\"capacity_stalled\":{},\"allocs\":{},\"max_turn_choices\":{}}}",
        n(End::Ended as usize),
        n(End::DecisionCap as usize),
        n(End::TurnCap as usize),
        n(End::Stalled as usize) + n(End::Failed as usize),
        n(End::Failed as usize),
        CAPACITY_GAMES.load(Relaxed),
        ALLOC_TOTAL.load(Relaxed),
        MAX_TURN_CHOICES.load(Relaxed),
    )
}

/// Notes the real choices the current turn's `Turn` frame counts (CR 733.3):
/// the most of any turn of this thread's game goes into the run's summary,
/// to fix the arm of the fragmented-loop rule. Read only.
pub(super) fn note_turn_choices(g: &super::game::St) {
    use gx_state::event::emit::frame;
    use gx_state::store::d04_control_stack::{FrameGame, FrameTurn};
    let at = FrameGame::SIZE + core::mem::offset_of!(FrameTurn, choices);
    let (Some(&kind), Some(b)) = (
        g.frames.get(FrameGame::SIZE + frame::KIND),
        g.frames.get(at..at + 2),
    ) else {
        return;
    };
    if kind == gx_core::control::FrameKind::Turn as u8 {
        let n = u32::from(u16::from_le_bytes([b[0], b[1]]));
        GAME.with(|c| c.set((c.get().0, c.get().1, c.get().2.max(n))));
    }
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
        let c = Counts {
            actions: 9,
            undone: 2,
            repeat: 4,
            no_answer: 0,
        };
        watched(&c);
        watched(&Counts {
            undone: 0,
            repeat: 1,
            ..c
        });
        stalled(2);
        allocated(5);
        GAME.with(|c| c.set((c.get().0, c.get().1, 9)));
        done(End::TurnCap);
        done(End::Ended);
        assert_eq!(
            summary(),
            "{\"games\":2,\"ended\":1,\"deccap\":0,\"turncap\":1,\"stalled\":0,\"engine_errors\":0,\"capacity_stalled\":1,\"allocs\":5,\"max_turn_choices\":9}"
        );
        assert_eq!(
            watched_line(),
            "pair: watched: 2 of 18 actions undone, longest repeat of one action 4, 0 decisions with no answer; \
             games with an undone action 1, ended by the decision cap 0, by the turn cap 1, stalled 0, in an engine error 0"
        );
        reset();
        assert!(summary().starts_with("{\"games\":0,"));
        assert!(watched_line().contains("0 of 0 actions undone"));
    }
}
