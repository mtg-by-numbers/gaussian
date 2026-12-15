// group: FollowsEdgesJ + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_j`: edge mutants for
//! switch-off-only `follows` ids of the CR 702 keyword rules 702.1d, 702.2c,
//! 702.2d, 702.11f, 702.11g, 702.15b and 702.15d (issue #3481, PR 10). Each
//! keeps the keyword on and breaks one boundary of its rule, scoped to its
//! real-Oracle scenario.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::chars::kw;
use gx_view::derive::Program;
use std::any::Any;

group! {
    FollowsEdgesJ;
    /// A filter "with [keyword]" matches only a creature whose printed
    /// keywords hold it: one that only has it granted survives the effect
    /// (CR 702.1d broken on "has" including a granted keyword).
    KeywordFilterPrintedOnly,
    /// Deathtouch counts only while its source is on the battlefield: a
    /// creature damaged by a deathtouch source in a graveyard is not
    /// destroyed (CR 702.2d broken on "no matter what zone").
    DeathtouchNeedsABattlefieldSource,
    /// One damage from a deathtouch attacker is not lethal for the assignment
    /// among blockers: of several blockers it kills in one damage step only
    /// the first dies and the player takes nothing from it (CR 702.2c broken
    /// on "any nonzero amount is lethal").
    DeathtouchTrampleNeedsToughness,
    /// "Hexproof from A and from B" keeps only its first quality (colours
    /// before types): the others are lost (CR 702.11f broken on "two separate hexproof abilities").
    HexproofFromFirstQualityOnly,
    /// "Hexproof from each color" keeps only its last colour (CR 702.11g
    /// broken on "for each possible quality").
    HexproofFromLastColourOnly,
    /// Lifelink counts only while its source is on the battlefield: damage
    /// dealt from a graveyard gains no life (CR 702.15d broken on "no matter
    /// what zone").
    LifelinkNeedsABattlefieldSource,
    /// The life a lifelink source gains is capped at the toughness of the
    /// creatures it killed in the step, not all the damage it dealt (CR
    /// 702.15b broken on "that much life").
    LifelinkGainCappedByToughness,
}

/// No rule-wide rows: each edge mutant is claim-scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KeywordFilterPrintedOnly,
        &["702.1d"],
        &["a-real-flying-damage-sweep-hits-a-printed-and-a-granted-flier"],
    ),
    (
        M::DeathtouchNeedsABattlefieldSource,
        &["702.2d"],
        &["a-real-deathtouch-source-in-a-graveyard-destroys-the-creature-it-damages"],
    ),
    (
        M::DeathtouchTrampleNeedsToughness,
        &["702.2c"],
        &["a-real-trample-deathtouch-attacker-assigns-one-to-each-blocker"],
    ),
    (
        M::HexproofFromFirstQualityOnly,
        &["702.11f"],
        &["a-real-hexproof-from-two-qualities-blocks-each-of-them"],
    ),
    (
        M::HexproofFromLastColourOnly,
        &["702.11g"],
        &["a-real-hexproof-from-each-colour-blocks-a-spell-of-any-colour"],
    ),
    (
        M::LifelinkNeedsABattlefieldSource,
        &["702.15d"],
        &["a-real-lifelink-source-in-a-graveyard-still-gains-life"],
    ),
    (
        M::LifelinkGainCappedByToughness,
        &["702.15b"],
        &["a-real-lifelink-attacker-gains-all-the-damage-it-deals-to-a-smaller-blocker"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::KeywordFilterPrintedOnly, "gx-compile::filter"),
    (M::DeathtouchNeedsABattlefieldSource, "gx-core::exec"),
    (M::DeathtouchTrampleNeedsToughness, "gx-core::control::combat"),
    (M::HexproofFromFirstQualityOnly, "gx-core::target"),
    (M::HexproofFromLastColourOnly, "gx-core::target"),
    (M::LifelinkNeedsABattlefieldSource, "gx-core::exec"),
    (M::LifelinkGainCappedByToughness, "gx-core::exec"),
];

/// Snapshot and hook plan (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// A card's "hexproof from" colours and types as the wrong engine reads them
/// (CR 702.11f, 702.11g; the real-card program asks through here).
pub(in crate::run::engine) fn hexproof_from(
    m: crate::run::engine::Mutation,
    (colours, types): (u8, u16),
) -> (u8, u16) {
    match m {
        crate::run::engine::Mutation::HexproofFromFirstQualityOnly if colours != 0 => {
            (colours.isolate_lowest_one(), 0)
        }
        crate::run::engine::Mutation::HexproofFromFirstQualityOnly => {
            (0, types.isolate_lowest_one())
        }
        crate::run::engine::Mutation::HexproofFromLastColourOnly if colours != 0 => {
            (1 << (7 - colours.leading_zeros()), types)
        }
        _ => (colours, types),
    }
}

impl<G: Layout> Game<G> {
    /// Slots on the battlefield before the action and not now, with their
    /// printed keywords and toughness; creatures only unless `any`.
    fn left_play(&mut self, b: &super::Before, any: bool) -> Vec<(usize, u64, i16)> {
        let n = self.n();
        let now: Vec<u8> = self.g.regions().slots.iter().map(|s| s.zone).collect();
        let gone: Vec<(usize, u16, u8)> = b
            .slots
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                zone::kind(s.zone, n) == ZoneKind::Battlefield
                    && now.get(*i).is_some_and(|z| zone::kind(*z, n) != ZoneKind::Battlefield)
            })
            .map(|(i, s)| (i, s.card, s.face))
            .collect();
        gone.into_iter()
            .map(|(i, c, f)| {
                let face = self.prog.face(c, f);
                (i, face.keywords, face.toughness)
            })
            .filter(|&(_, _, t)| any || t > 0)
            .collect()
    }

    /// Puts the slot `i` back as it was before the action.
    fn undo_slot(&mut self, b: &super::Before, i: usize) {
        if let Some(old) = b.slots.get(i).copied() {
            self.write_slot(i, |s| *s = old);
        }
    }

    /// Whether, before the action, a card with a `keyword` face was on the
    /// battlefield (`on`) or in any other zone (`!on`).
    fn had_keyword(&mut self, b: &super::Before, keyword: u64, on: bool) -> bool {
        let n = self.n();
        let rows: Vec<(bool, u16, u8)> = b
            .slots
            .iter()
            .map(|s| (zone::kind(s.zone, n) == ZoneKind::Battlefield, s.card, s.face))
            .collect();
        rows.into_iter()
            .any(|(bf, c, f)| bf == on && self.prog.face(c, f).keywords & keyword != 0)
    }

    /// [`M::KeywordFilterPrintedOnly`].
    fn flying_printed_only(&mut self, b: &super::Before) {
        for (i, keywords, _) in self.left_play(b, false) {
            if keywords & kw::FLYING == 0 {
                self.undo_slot(b, i);
            }
        }
    }

    /// [`M::DeathtouchNeedsABattlefieldSource`].
    fn deathtouch_in_play_only(&mut self, b: &super::Before) {
        if self.had_keyword(b, kw::DEATHTOUCH, true) || !self.had_keyword(b, kw::DEATHTOUCH, false)
        {
            return;
        }
        for (i, ..) in self.left_play(b, false) {
            self.undo_slot(b, i);
        }
    }

    /// [`M::DeathtouchTrampleNeedsToughness`]: an attacking deathtouch
    /// creature killed two or more others, so all but the first are back and
    /// no life was lost.
    fn deathtouch_spread_lost(&mut self, b: &super::Before) {
        let n = self.n();
        let attacking = b.slots.iter().any(|s| {
            zone::kind(s.zone, n) == ZoneKind::Battlefield
                && s.status & status::ATTACKING != 0
                && self.prog.face(s.card, s.face).keywords & kw::DEATHTOUCH != 0
        });
        if !attacking {
            return;
        }
        let killed: Vec<usize> = self
            .left_play(b, false)
            .into_iter()
            .filter(|&(_, keywords, _)| keywords & kw::DEATHTOUCH == 0)
            .map(|(i, ..)| i)
            .collect();
        if killed.len() < 2 {
            return;
        }
        for &i in &killed[1..] {
            self.undo_slot(b, i);
        }
        for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
            s.life = *l;
        }
    }

    /// [`M::LifelinkNeedsABattlefieldSource`].
    fn lifelink_in_play_only(&mut self, b: &super::Before) {
        if self.had_keyword(b, kw::LIFELINK, true) || !self.had_keyword(b, kw::LIFELINK, false) {
            return;
        }
        for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
            s.life = *l;
        }
    }

    /// [`M::LifelinkGainCappedByToughness`].
    fn lifelink_gain_capped(&mut self, b: &super::Before) {
        let cap: i32 = self
            .left_play(b, false)
            .into_iter()
            .filter(|&(_, keywords, _)| keywords & kw::LIFELINK == 0)
            .map(|(_, _, t)| i32::from(t))
            .sum();
        if cap == 0 || !self.had_keyword(b, kw::LIFELINK, true) {
            return;
        }
        for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
            if s.life > *l + cap {
                s.life = *l + cap;
            }
        }
    }
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::KeywordFilterPrintedOnly => g.flying_printed_only(b),
            M::DeathtouchNeedsABattlefieldSource => g.deathtouch_in_play_only(b),
            M::DeathtouchTrampleNeedsToughness => g.deathtouch_spread_lost(b),
            M::LifelinkNeedsABattlefieldSource => g.lifelink_in_play_only(b),
            M::LifelinkGainCappedByToughness => g.lifelink_gain_capped(b),
            M::HexproofFromFirstQualityOnly | M::HexproofFromLastColourOnly => {}
        }
        Ok(())
    }
}
