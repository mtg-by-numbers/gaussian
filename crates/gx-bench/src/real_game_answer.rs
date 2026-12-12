// A [`RealWorld`] step split at its choice, included by `transition.rs` after
// `real_game.rs`: what happens before a policy chooses (the livelock guard
// and the turn count) and after (the apply and the counts), so a driver may
// answer a decision with its own choice (the play runner's search seat)
// exactly as [`RealWorld::play_j`] answers it with the fixed policy's.

impl RealWorld {
    /// Before a choice: the Commander policy's livelock guard (`Some(Over)`
    /// and a counted stall once the game stops making turns), then the turn
    /// count.
    fn before(&mut self) -> Option<Outcome> {
        if self.policy == Policy::Commander && self.stats.decisions >= MAX_DECISIONS {
            // A livelock guard: the game stopped making turns; a counted stall.
            self.cmdr.stalls = self.cmdr.stalls.saturating_add(1);
            return Some(Outcome::Over);
        }
        let active = self.g.header.seat_fields[2];
        if active != self.active {
            self.active = active;
            self.turn += 1;
        }
        // Real turns: the turn plan's count of `TurnBegin`s (the mulligan
        // round is no turn).
        self.stats.turns = EmitStore::regions(&mut *self.g).turn_plan.turn_no;
        None
    }

    /// After a choice: applies index `i` of `d`'s list and updates the counts.
    fn answered<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Outcome, Error> {
        self.stats.chosen = self.code_at(d, i);
        let c0 = self.cursor();
        let before = self.life();
        let o = self.apply::<J>(d, i).map_err(Error::of("apply"))?;
        self.stats.decisions += 1;
        if (stepid::ATTACKERS..=stepid::DAMAGE).contains(&c0) {
            self.stats.combat_damage += (before - self.life()).max(0);
        }
        if o == Outcome::Over {
            self.stats.over = true;
        }
        self.stats.winners = self.g.header.seat_fields[5];
        for (l, s) in self.stats.life.iter_mut().zip(self.g.seats.iter()) {
            *l = s.life;
        }
        Ok(o)
    }

    /// [`Self::play_j`] with the driver's choice `i` (an index into `d`'s
    /// list, [`Self::posed`]) in place of the fixed policy's.
    pub fn play_at<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Outcome, Error> {
        if let Some(o) = self.before() {
            return Ok(o);
        }
        self.answered::<J>(d, i)
    }

    /// The live position a driver searches from: the store, `derived`, the
    /// program, and `d`'s legal list written into `out` (its length last).
    pub fn posed<'a>(
        &'a mut self,
        d: &Decision,
        out: &mut [u32; 512],
    ) -> (&'a St, &'a Dv, &'a dyn gx_view::ce::part::Program, usize) {
        let n = self.list(d, out);
        (&*self.g, &*self.d, &self.real.book, n)
    }

    /// The live position, with nothing listed or refreshed.
    pub fn position(&self) -> (&St, &Dv) {
        (&self.g, &self.d)
    }
}
