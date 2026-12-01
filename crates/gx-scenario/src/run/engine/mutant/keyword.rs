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

group! {
    Keyword;
    /// No permanent is ever summoning sick: the `sick` setup flag writes
    /// nothing and every action clears the bit (CR 302.6).
    SicknessIgnored,
    /// The card table drops haste (CR 702.10b).
    NoHaste,
    /// The card table drops defender (CR 702.3b).
    NoDefender,
    /// The card table drops vigilance (CR 702.20b).
    NoVigilance,
    /// The card table drops flying (CR 702.9b).
    NoFlying,
    /// The card table drops reach (CR 702.17b).
    NoReach,
    /// The card table drops menace (CR 702.111b).
    NoMenace,
    /// The card table drops first strike: no first-strike damage step (CR 702.7b, 510.4).
    NoFirstStrike,
    /// The card table drops double strike (CR 702.4b).
    NoDoubleStrike,
    /// The card table drops trample (CR 702.19b).
    NoTrample,
    /// The card table drops deathtouch (CR 702.2b, 702.2c).
    NoDeathtouch,
    /// The card table drops lifelink (CR 702.15b, 120.3f).
    NoLifelink,
    /// The card table drops infect (CR 702.90b, 702.90c, 120.3b).
    NoInfect,
    /// The card table drops wither (CR 702.80b, 120.3d).
    NoWither,
    /// The card table drops indestructible (CR 702.12b).
    NoIndestructible,
    /// Keyword counters are ordinary counter kinds: layer 6 grants nothing (CR 122.1b).
    KeywordCountersUnread,
    /// The card table drops protection (CR 702.16b, 702.16c, 702.16e, 702.16f).
    NoProtection,
    /// A menace attacker may be blocked by one creature: the card table
    /// drops menace (CR 509.1c, 702.111b).
    MenaceLoneBlock,
    /// The block check ignores landwalk: a landwalker is blocked while the
    /// defending player controls a land of its type (CR 702.14c).
    LandwalkIgnored,
    /// Landwalk is unconditional: a landwalker can't be blocked even when the
    /// defending player controls no matching land (CR 702.14c).
    LandwalkAlways,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SicknessIgnored, &["302.6"]),
    (M::NoHaste, &["702.10b"]),
    (M::NoDefender, &["702.3b", "508.1c"]),
    (M::NoVigilance, &["702.20b"]),
    (M::NoFlying, &["702.9b"]),
    (M::NoReach, &["702.17b"]),
    (M::NoMenace, &["702.111b"]),
    (M::NoFirstStrike, &["702.7b", "702.7c", "702.4c", "510.4"]),
    (M::NoDoubleStrike, &["702.4b"]),
    (M::NoTrample, &["702.19b"]),
    (M::NoDeathtouch, &["702.2b", "702.2c", "702.2d"]),
    (M::NoLifelink, &["702.15b", "702.15d", "702.15e", "120.3f"]),
    (M::NoInfect, &["702.90b", "702.90c", "120.3b"]),
    (M::NoWither, &["702.80b", "120.3d"]),
    (M::NoIndestructible, &["702.12b"]),
    (M::KeywordCountersUnread, &["122.1b", "702.4d", "702.4c", "702.7c"]),
    (M::NoProtection, &["702.16b", "702.16c", "702.16e", "702.16f", "702.16h", "702.16i"]),
    (M::NoHaste, &["702.10c"]),
    (M::MenaceLoneBlock, &["702.111b"]),
    (M::LandwalkIgnored, &["702.14c"]),
    (M::LandwalkAlways, &["702.14c"]),
];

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
            // A menace attacker is blocked by one creature as by any other
            // (CR 509.1c, 702.111b).
            Mutation::MenaceLoneBlock => kw::MENACE,
            _ => self.owed_keywords() | self.cr_702a_keywords() | self.cr702b_keywords(),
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
