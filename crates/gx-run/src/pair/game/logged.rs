//! `gx-run::pair::game::logged`: a game under a journal mode and an event log
//! of the caller's choosing: its start, and a seat's concession with the step
//! that follows it.
//!
//! Design: `docs/hld/26-policies.md` (the harness) and
//! `docs/hld/13-multiplayer.md` ("A seat leaves"). `faults` plays a game
//! under the `Full` journal this way to write its event trace; every other
//! caller starts through [`Live::begin_rotated`], under no journal.

use super::*;

impl Live {
    /// [`Live::begin_rotated`] under journal mode `J` with event log `log`, so the
    /// log holds the game from its first row.
    pub fn begin_with<J: Journal, L: FullLog>(
        t: &Tables,
        game: u64,
        deck_shift: usize,
        log: &mut L,
    ) -> Result<Live, String> {
        let seed = seed_of(game);
        let (mut g, mut d, mut x) = share::take_live_bufs();
        g.set_rng(&Xoshiro256::from_seed(seed));
        let dec = start::<J, L>(t, deck_shift, (&mut g, &mut d, &mut x), &t.book, log)?;
        Ok(Live {
            g,
            d,
            x,
            dec,
            ordinal: [0; N],
            left_at: [None; N],
            decisions: 0,
            over: false,
            seats: t.seats,
            seed,
        })
    }

    /// Seat `seat` concedes (CR 104.3a), as a session lets it between two answers:
    /// `control::game::leave` alone. `Ok(false)` when the engine wrote nothing (the seat
    /// is gone, or another seat's cast or activation is open and the concession waits);
    /// after `Ok(true)` the caller steps the game on ([`Live::step_with`]).
    pub fn leave_with<J: Journal, L: FullLog>(
        &mut self,
        t: &Tables,
        seat: u8,
        log: &mut L,
    ) -> Result<bool, String> {
        let mut src = StoreRng;
        let program: &dyn gx_view::ce::part::Program = &t.book;
        let mut env = Env::new(&mut src, program, &mut *self.x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut self.g, &mut self.d, log, &mut env);
        gx_core::control::game::leave(&mut cx, 1 << seat)
            .map_err(|e| format!("leave refused: {e:?}"))
    }

    /// One `control::step` after a departure: `Ok(true)` at the next decision,
    /// `Ok(false)` at the game's end, as [`Live::apply_with`] answers.
    pub fn step_with<J: Journal, L: FullLog>(
        &mut self,
        t: &Tables,
        log: &mut L,
    ) -> Result<bool, String> {
        let mut src = StoreRng;
        let program: &dyn gx_view::ce::part::Program = &t.book;
        let mut env = Env::new(&mut src, program, &mut *self.x);
        match step::<J, L, St, StoreRng>(&mut self.g, &mut self.d, log, &mut env) {
            Ok(Outcome::Decision(next)) => {
                self.dec = next;
                Ok(true)
            }
            Ok(Outcome::Over) => {
                self.over = true;
                Ok(false)
            }
            Ok(Outcome::Halt(k)) => Err(format!("halted at {k:?} after a concession")),
            Err(e) => Err(format!("step after a concession refused: {e:?}")),
        }
    }
}
