//! The end of one canonical parity game for `CanonSession`: the trace's end
//! record and the per-game counters in `CanonGameOut`.

use gx_bench::transition::n4::N;
use gx_core::control::Outcome;
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::{CanonGameOut, CanonSession};

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn finish(mut self, o: Outcome, start_line: String) -> CanonGameOut {
        let r = EmitStore::regions(self.g);
        let turns = r.turn_plan.turn_no;
        let mut life = [0i32; N];
        for (l, s) in life.iter_mut().zip(r.seats.iter()) {
            *l = s.life;
        }
        let winners = r.header.seat_fields[5];
        let winner = if !self.stopped && matches!(o, Outcome::Over) && winners.count_ones() == 1 {
            winners.trailing_zeros() as i8
        } else {
            -1
        };
        self.out
            .end(winner, turns, self.canon, self.native, self.elided);
        std::mem::take(&mut self.out.chance).park();
        let (pay, pay_unknown) = self.pay.counts();
        let pay_policy_diff = self.follow.policy_diff();
        let pay_offer_diff = self.follow.offer_diff();
        let offer_lines = self.follow.offer_lines().join("\n");
        let ls_counts = self.ls.counts();
        let ls_lines = self.ls.lines().to_owned();
        CanonGameOut {
            turns,
            canon: self.canon,
            native: self.native,
            elided: self.elided,
            lands: self.lands,
            casts: self.casts,
            attackers: self.attackers,
            life,
            winner,
            stalled: self.stalled,
            rolling: self.out.rolling,
            start_line,
            trace_lines: self.out.trace,
            pay,
            pay_unknown,
            pay_policy_diff,
            pay_offer_diff,
            offer_lines,
            ls_lines,
            ls_counts,
        }
    }
}
