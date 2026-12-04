//! `gx-server::session::deferred`: the pending concessions (#433), flushed
//! after a settled answer (CR 104.3a, 800.4a).

use gx_core::control::StepError;
use gx_core::control::game;
use gx_view::ce::part::Program;

use super::{Departed, N, Refusal, Session, State, record};

impl<P: Program> Session<P> {
    /// The pending concessions (#433), after a settled answer: while some
    /// wait, the game is posed and no other seat's cast or activation is
    /// open (a decision a pending seat answers does not block, CR 104.3a),
    /// each pending seat leaves in seat order as a concession does, its
    /// leave row appended to `rows`. Seats that left meanwhile (a loss) are
    /// dropped; a game that ended drops them all.
    pub(super) fn flush_deferred(&mut self, rows: &mut Vec<record::Row>) -> Result<(), Refusal> {
        let engine = |e: StepError| Refusal::Engine(format!("{e:?}"));
        for _ in 0..N {
            if !matches!(self.state, State::Posed(_)) {
                self.deferred = 0;
            }
            let live = self.live(|cx| Ok(cx.live_mask())).map_err(engine)?;
            let mask = self.deferred & live;
            self.deferred = mask;
            // The lowest pending seat whose own departure does not wait: the
            // mask as a whole is not blocked when one seat answers, yet a
            // lower seat alone still is (CR 104.3a, #1636).
            let mut next = None;
            for seat in (0..N as u8).filter(|s| mask & (1 << s) != 0) {
                if !self
                    .live(|cx| game::blocked(cx, 1 << seat))
                    .map_err(engine)?
                {
                    next = Some(seat);
                    break;
                }
            }
            let Some(seat) = next else {
                return Ok(());
            };
            match self.depart(seat)? {
                Departed::Left => {
                    self.deferred &= !(1 << seat);
                    rows.push(record::Row::leave(seat, self.log.hash));
                }
                Departed::Gone => self.deferred &= !(1 << seat),
                // The seat stays pending: a concession is never dropped.
                Departed::Waits => return Ok(()),
            }
        }
        Ok(())
    }
}
