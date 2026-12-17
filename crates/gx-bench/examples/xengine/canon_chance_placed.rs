//! The bottom record of cards that come to a library from outside it, each by a
//! move of its own (CR 401.4, 702.85a).

use super::{BottomRec, ChanceLog, ChanceRow, LibOp, Pos, Row, before_picks, zone};

impl ChanceLog {
    /// After a move to the bottom of the library `to`: when the last `k` rows
    /// are such moves and the `k - 1` before them the picks at bounds `k` down
    /// to 2 that order them (`random_into_library`, which names no seat), logs
    /// their record, and the picks stop counting as unshared.
    pub(super) fn placed_rows(&mut self, to: u8) {
        let moved = |r: &Row| match r {
            Row::Lib(LibOp::Move(s, t, Pos::Bottom)) if *t == to => Some(*s),
            _ => None,
        };
        let mut order: Vec<u16> = self.rows.iter().rev().map_while(moved).collect();
        order.reverse();
        let k = order.len();
        let Some(from) = (self.rows.len() + 1).checked_sub(2 * k).filter(|_| k >= 2) else {
            return;
        };
        let pick = |r: &Row, bound: usize| match r {
            Row::Chance(ChanceRow::Pick(_, a, b)) if *a as usize == bound && b < a => Some(*b),
            _ => None,
        };
        // A pick at bound `k + 1` before them: one more card is still to come.
        if from > 0 && pick(&self.rows[from - 1], k + 1).is_some() {
            return;
        }
        let picks = self.rows[from..from + k - 1].iter().zip((2..=k).rev());
        let Some(picks) = picks.map(|(r, n)| pick(r, n)).collect::<Option<Vec<u32>>>() else {
            return;
        };
        let seat = (0u8..)
            .take(self.libs.len())
            .find(|&s| zone::library(usize::from(s)) == to);
        let Some((seat, before)) = seat.zip(before_picks(&order, &picks)) else {
            return;
        };
        for r in &mut self.rows[from..from + k - 1] {
            *r = Row::Lib(LibOp::Nop);
        }
        self.chances -= k as u64 - 1;
        self.bottoms += 1;
        self.bottom_draws += k as u64 - 1;
        self.rows.push(Row::Placed(BottomRec {
            seat,
            order,
            before,
        }));
    }
}
