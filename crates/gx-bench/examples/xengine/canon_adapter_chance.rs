//! The leader's chance check (`CanonSession::check_chance`): post-deal
//! shuffles become `R` records for the follower (`crate::canon_chance`); any
//! other random result excludes the game.

use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_view::ce::part::Program;

use super::CanonSession;
use crate::canon_chance::r_line;

impl<P: Program> CanonSession<'_, P> {
    /// Writes the shuffles since the last call as `R` records and excludes
    /// the game on any random result they do not explain: a non-shuffle
    /// `Chance` row, or a draw from the chance source that no shuffle row
    /// accounts for (CR 701.24a: a shuffle's order is shared, the rest is not).
    pub(super) fn check_chance(&mut self) {
        // A shuffle staged under an open mark may still roll back.
        if self.out.chance.share && EmitStore::regions(self.g).mb.open_marks() == 0 {
            for rec in self.out.chance.take_shuffles() {
                let line = r_line(self.out.game_idx, self.k, &rec);
                self.out.pay_line(&line);
            }
        }
        if self.chance_noted {
            return;
        }
        let cur_rng = EmitStore::regions(self.g).header.rng;
        let why = if !self.out.chance.share {
            // Shuffles are not shared: any random result excludes the game.
            (self.rng.draws > 0 || cur_rng != self.rng_after_deal).then_some("shuffles not shared")
        } else if self.out.chance.chances() > 0 {
            Some("non-shuffle random result")
        } else if self.rng.draws > self.out.chance.shuffles() {
            Some("random draw not explained by a shuffle")
        } else if self.out.chance.shuffles() == 0 && cur_rng != self.rng_after_deal {
            Some("random state moved with no shuffle")
        } else {
            None
        };
        if let Some(why) = why {
            self.chance_noted = true;
            let msg = format!(
                "random result after the deal ({why}; draws={}, shuffles={})",
                self.rng.draws,
                self.out.chance.shuffles()
            );
            self.out.exception(self.k, ExceptionClass::Chance, &msg);
        }
    }
}
