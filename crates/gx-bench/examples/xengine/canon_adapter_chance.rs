//! The leader's chance check (`CanonSession::check_chance`): post-deal
//! shuffles become `R` records for the follower (`crate::canon_chance`); any
//! other random result excludes the game.

use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::CanonSession;
use crate::canon_chance::{r_bottom_line, r_line};

impl<P: Program> CanonSession<'_, P> {
    /// Every seat's library slots, top first.
    pub(super) fn library_slots(&mut self) -> Vec<Vec<u16>> {
        let r = EmitStore::regions(self.g);
        (0..r.n)
            .map(|s| zone::segment(r.order, r.zones, r.index, zone::library(s)).to_vec())
            .collect()
    }

    /// Writes the shuffles since the last call as `R` records and excludes
    /// the game on any random result they do not explain: a non-shuffle
    /// `Chance` row, or a draw from the chance source that no shuffle row
    /// accounts for (CR 701.24a: a shuffle's order is shared, the rest is not).
    pub(super) fn check_chance(&mut self) {
        // A shuffle staged under an open mark may still roll back.
        if self.out.chance.share && EmitStore::regions(self.g).mb.open_marks() == 0 {
            let recs = self.out.chance.take_shuffles();
            let libs = self.library_slots();
            // The followed moves must end where the store is, or the
            // pre-shuffle orders they gave are not to be trusted.
            let sound = self.out.chance.followed() == libs.as_slice();
            for rec in recs {
                let refs = rec.before.as_ref().filter(|_| sound).and_then(|slots| {
                    slots
                        .iter()
                        .map(|&s| self.refs.ref_of(self.g, s))
                        .collect::<Option<Vec<u16>>>()
                });
                let line = r_line(self.out.game_idx, self.k, &rec, refs.as_deref());
                self.out.pay_line(&line);
                self.out.chance.recycle_order(rec.order);
            }
            let mut unnamed = false;
            for rec in self.out.chance.take_bottoms() {
                let refs = rec
                    .before
                    .iter()
                    .map(|&s| self.refs.ref_of(self.g, s))
                    .collect::<Option<Vec<u16>>>();
                match refs.and_then(|r| r_bottom_line(self.out.game_idx, self.k, &rec, &r)) {
                    Some(line) => self.out.pay_line(&line),
                    None => unnamed = true,
                }
            }
            self.out.chance.set_baseline(libs);
            if unnamed && !self.chance_noted {
                self.chance_noted = true;
                let msg = "random result after the deal (a bottom order's cards have no ref)";
                self.out.exception(self.k, ExceptionClass::Chance, msg);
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
        } else if self.rng.draws > self.out.chance.explained() {
            Some("random draw not explained by a shuffle")
        } else if self.out.chance.explained() == 0 && cur_rng != self.rng_after_deal {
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
