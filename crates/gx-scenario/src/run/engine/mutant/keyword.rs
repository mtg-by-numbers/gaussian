//! `gx-scenario::run::engine::mutant::keyword`: the keyword mutations
//! (302.6, 702; gx-8f2b). Each keyword mutation reads the card table
//! wrongly: the def's keyword bit is dropped from its layer-0 face, so
//! every reader (`chars`, combat units, damage results, `exec`) sees a card
//! without it. `SicknessIgnored` clears the summoning-sick status after
//! each action and makes the `sick` setup flag write nothing. A fixture,
//! never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::zone::status;
use gx_view::chars::kw;

impl Mutation {
    /// The keyword bits the card table drops under this mutation.
    pub(in crate::run::engine) fn dropped_keywords(self) -> u64 {
        match self {
            Mutation::NoHaste => kw::HASTE,
            Mutation::NoDefender => kw::DEFENDER,
            Mutation::NoVigilance => kw::VIGILANCE,
            Mutation::NoFlying => kw::FLYING,
            Mutation::NoReach => kw::REACH,
            Mutation::NoMenace => kw::MENACE,
            Mutation::NoFirstStrike => kw::FIRST_STRIKE,
            Mutation::NoDoubleStrike => kw::DOUBLE_STRIKE,
            Mutation::NoTrample => kw::TRAMPLE,
            Mutation::NoDeathtouch => kw::DEATHTOUCH,
            Mutation::NoLifelink => kw::LIFELINK,
            Mutation::NoInfect => kw::INFECT,
            Mutation::NoWither => kw::WITHER,
            Mutation::NoIndestructible => kw::INDESTRUCTIBLE,
            _ => self.owed_keywords() | self.fx8_keywords(),
        }
    }
}

impl<G: Layout> Game<G> {
    /// Whether the `sick` setup flag writes `status::SICK` (CR 302.6).
    pub(in crate::run::engine) fn sickness_kept(&self) -> bool {
        self.mutation != Mutation::SicknessIgnored
    }

    /// CR 302.6 broken: no permanent stays summoning sick past an action.
    pub(in crate::run::engine) fn keyword_after(&mut self) {
        if self.mutation != Mutation::SicknessIgnored {
            return;
        }
        let sick: Vec<usize> = {
            let r = self.g.regions();
            (0..r.slots.len())
                .filter(|&i| r.slots.get(i).is_some_and(|s| s.status & status::SICK != 0))
                .collect()
        };
        for si in sick {
            self.write_slot(si, |s| s.status &= !status::SICK);
        }
    }
}
