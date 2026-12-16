//! What this seat has aimed at this turn, so that a loop it keeps going with
//! its own choices ends (CR 733.3).
//!
//! Three permanents that each exile another until they leave can go round for
//! ever: every entry is a new object and a real choice, so the engine ends
//! nothing. The bot's answer depends on the position alone, so it would make
//! the same choice each time. A card it has chosen [`ROUNDS`] times in one turn
//! is therefore passed over while another target is listed.

use gx_encode::SeatView;
use gx_encode::view::Named;

/// How often one card may be chosen in a turn before another target goes first.
pub(super) const ROUNDS: u8 = 8;

/// The cards counted in one turn; past them a choice is not counted.
const CARDS: usize = 8;

/// This turn's targets: each card, whose it was, and how often.
#[derive(Clone, Copy, Debug)]
pub(super) struct Aims {
    turn: u32,
    cells: [(u16, u8, u8); CARDS],
    used: u8,
}

impl Aims {
    pub(super) const NEW: Aims = Aims {
        turn: u32::MAX,
        cells: [(0, 0, 0); CARDS],
        used: 0,
    };

    /// Copies only the live prefix `..src.used` of the target table.
    #[inline]
    pub(super) fn fork_from(&mut self, src: &Self) {
        self.turn = src.turn;
        self.used = src.used;
        let n = usize::from(src.used);
        if n != 0 {
            self.cells[..n].copy_from_slice(&src.cells[..n]);
        }
    }

    /// Starts over when turn `t` is a new one (CR 500.1).
    pub(super) fn turn(&mut self, t: u32) {
        if self.turn != t {
            *self = Aims {
                turn: t,
                ..Aims::NEW
            };
        }
    }

    /// The card `n` names and its controller; a seat or an unknown card is not
    /// counted. A card that left and came back is a new object, but the same
    /// card (CR 400.7).
    fn key(v: &SeatView<'_>, n: Named) -> Option<(u16, u8)> {
        let Named::Object(at) = n else {
            return None;
        };
        let o = v.object_at(at)?;
        (o.card != 0).then_some((o.card, o.controller))
    }

    /// Whether `n` was chosen [`ROUNDS`] times this turn.
    pub(super) fn tired(&self, v: &SeatView<'_>, n: Named) -> bool {
        self.used != 0 && Self::key(v, n).is_some_and(|k| self.over(k))
    }

    fn over(&self, k: (u16, u8)) -> bool {
        self.cells[..usize::from(self.used)]
            .iter()
            .any(|c| (c.0, c.1) == k && c.2 >= ROUNDS)
    }

    /// Counts the choice of `n`.
    pub(super) fn note(&mut self, v: &SeatView<'_>, n: Named) {
        if let Some(k) = Self::key(v, n) {
            self.count(k);
        }
    }

    fn count(&mut self, k: (u16, u8)) {
        let used = usize::from(self.used);
        if let Some(c) = self.cells[..used].iter_mut().find(|c| (c.0, c.1) == k) {
            c.2 = c.2.saturating_add(1);
        } else if let Some(c) = self.cells.get_mut(used) {
            *c = (k.0, k.1, 1);
            self.used += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Aims, CARDS, ROUNDS};

    /// CR 733.3: a card is passed over after [`ROUNDS`] choices in one turn,
    /// another player's copy of it is counted apart, and a new turn forgets.
    #[test]
    fn a_card_tires_within_one_turn_only() {
        let mut a = Aims::NEW;
        a.turn(5);
        for _ in 0..ROUNDS {
            assert!(!a.over((7, 1)));
            a.count((7, 1));
        }
        a.turn(5);
        assert!(a.over((7, 1)));
        assert!(!a.over((7, 2)));
        a.turn(6);
        assert!(!a.over((7, 1)));
    }

    /// A card past the table is never passed over: the answer is as before.
    #[test]
    fn a_full_table_counts_no_new_card() {
        let mut a = Aims::NEW;
        a.turn(1);
        for card in 0..=CARDS as u16 {
            for _ in 0..ROUNDS {
                a.count((card + 1, 1));
            }
        }
        assert!(a.over((CARDS as u16, 1)));
        assert!(!a.over((CARDS as u16 + 1, 1)));
    }
}
