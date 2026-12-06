//! How far a scored simulation reached (evalmix C08): its leaf's depth in
//! searched points, the game decisions from the root to it, and whether it
//! stands in the searching seat's next turn. Report-only: the counts go to
//! [`Outcome`] and nothing reads them to choose. Integer counts, no
//! allocation; a child module of `select` so that file stays under the cap.

use gx_state::event::EmitStore;

use crate::tree::{DECISION_BINS, Outcome, POINT_BINS};

use super::{Policy, Searcher, Sim};

/// Where a world stands in the game: its turn number, its active seat and the
/// game's seat count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    turn: u32,
    active: u8,
    seats: u32,
}

impl Mark {
    /// Whether `leaf` stands in `seat`'s next turn or later, seen from `self`
    /// (the root): a later turn `seat` is active in, or a turn at least the
    /// game's seat count on, by which every seat has had a turn (extra and
    /// skipped turns aside).
    pub(super) fn reached(self, leaf: Mark, seat: u8) -> bool {
        let on = leaf.turn.saturating_sub(self.turn);
        on > 0 && (leaf.active == seat || on >= self.seats)
    }
}

/// The bin of `v` among `n`: `v` itself, the last bin for anything larger.
fn bin(v: u32, n: usize) -> usize {
    usize::try_from(v).map_or(n - 1, |v| v.min(n - 1))
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// Where the world stands now.
    pub(super) fn mark(&mut self) -> Mark {
        let r = EmitStore::regions(&mut *self.world.g);
        // The header's `n_seats`, clamped to the layout's N as the engine reads it.
        let n = usize::from(r.header.seat_fields.first().copied().unwrap_or(0));
        let seats = if (1..=r.n).contains(&n) { n } else { r.n };
        Mark {
            turn: r.turn_plan.turn_no,
            active: r.turn_plan.active,
            seats: u32::try_from(seats).unwrap_or(u32::MAX),
        }
    }

    /// Counts a scored simulation's leaf, where the world stands, against the
    /// root's mark `start`.
    pub(super) fn count_leaf(&mut self, start: Mark, sim: &Sim, out: &mut Outcome) {
        let leaf = self.mark();
        out.leaf_points[bin(sim.points, POINT_BINS)] += 1;
        let decisions = sim.ord.saturating_sub(1).saturating_add(sim.spent);
        out.leaf_decisions[bin(decisions, DECISION_BINS)] += 1;
        out.next_turn += u32::from(start.reached(leaf, sim.searching));
    }
}

#[cfg(test)]
mod tests {
    use super::{Mark, bin};

    const fn at(turn: u32, active: u8) -> Mark {
        Mark {
            turn,
            active,
            seats: 4,
        }
    }

    #[test]
    fn the_next_turn_is_a_later_turn_of_the_seat_or_a_full_round_on() {
        let root = at(5, 1);
        assert!(!root.reached(at(5, 1), 1), "the same turn");
        assert!(!root.reached(at(6, 2), 1), "an opponent's turn");
        assert!(root.reached(at(9, 1), 1), "the seat's next turn");
        assert!(root.reached(at(9, 2), 1), "a full round on");
        assert!(!at(5, 3).reached(at(7, 1), 0), "two turns on, another seat");
        assert!(at(5, 3).reached(at(6, 0), 0), "the seat is next");
    }

    #[test]
    fn a_value_past_the_last_bin_lands_in_it() {
        assert_eq!(bin(0, 4), 0);
        assert_eq!(bin(3, 4), 3);
        assert_eq!(bin(4, 4), 3);
        assert_eq!(bin(u32::MAX, 4), 3);
    }
}
