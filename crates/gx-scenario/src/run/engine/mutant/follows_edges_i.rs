// group: FollowsEdgesI + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_i`: edge mutants for
//! switch-off-only `follows` ids of the CR 702 keywords deathtouch,
//! first strike, double strike and indestructible (issue #3481, PR 9). Each
//! keeps the keyword on and breaks one boundary of it, scoped to its
//! real-Oracle scenario.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::Event;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, ZoneKind, pack_dest, status};
use gx_view::chars::kw;
use gx_view::derive::Program;
use std::any::Any;

group! {
    FollowsEdgesI;
    /// A creature with indestructible is destroyed once its marked damage
    /// reaches twice its toughness (CR 702.12b broken on the "aren't destroyed
    /// by lethal damage" edge: any amount of it).
    IndestructibleDiesToOverkill,
    /// Any damaged creature is destroyed while a creature with deathtouch is
    /// on the battlefield (CR 702.2b broken on the "dealt damage by a source
    /// with deathtouch" edge).
    DeathtouchSourceNotChecked,
    /// A creature with first strike or double strike that kills its blocker in
    /// the first combat damage step is still dealt that blocker's damage (CR
    /// 702.7b and 702.4b broken on the "only creatures with first strike or
    /// double strike assign damage" edge).
    FirstStrikeVictimStrikesBack,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::IndestructibleDiesToOverkill,
        &["702.12b"],
        &["a-real-indestructible-creature-survives-damage-far-above-its-toughness"],
    ),
    (
        M::DeathtouchSourceNotChecked,
        &["702.2b"],
        &["a-real-creature-damaged-beside-a-deathtouch-creature-survives"],
    ),
    (
        M::FirstStrikeVictimStrikesBack,
        &["702.7b", "702.4b"],
        &[
            "a-real-first-strike-attacker-kills-its-blocker-unharmed",
            "a-real-double-strike-attacker-kills-its-blocker-unharmed",
        ],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::IndestructibleDiesToOverkill, "gx-core::exec"),
    (M::DeathtouchSourceNotChecked, "gx-core::control::sba"),
    (M::FirstStrikeVictimStrikesBack, "gx-core::control::combat"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// The battlefield permanents: slot index, object, printed keywords,
    /// printed power and toughness, marked damage and status.
    fn bf_rows(&mut self) -> Vec<Row> {
        let n = self.n();
        let rows: Vec<_> = self
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| zone::kind(s.zone, n) == ZoneKind::Battlefield)
            .map(|(i, s)| (i, s.card, s.face, s.incarnation, s.damage, s.status))
            .collect();
        rows.into_iter()
            .map(|(i, c, f, inc, dmg, st)| {
                let face = self.prog.face(c, f);
                let obj = ObjRef { slot: i as u16, incarnation: inc };
                (i, obj, face.keywords, face.power, face.toughness, dmg, st)
            })
            .collect()
    }

    /// Puts `obj` in its owner's graveyard.
    fn bury(&mut self, obj: ObjRef) -> Result<(), Refusal> {
        let owner = self
            .g
            .regions()
            .slots
            .get(usize::from(obj.slot))
            .map_or(0, |s| s.owner());
        let dest = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        self.emit(Event::zone_move(0, obj.to_u32(), dest, Cause::Effect))?;
        Ok(())
    }
}

/// One battlefield permanent, as [`Game::bf_rows`] reads it.
type Row = (usize, ObjRef, u64, i16, i16, u16, u16);

impl<G: Layout> Game<G> {
    /// [`M::IndestructibleDiesToOverkill`].
    fn overkill_kills(&mut self, rows: &[Row]) -> Result<(), Refusal> {
        for &(_, obj, keywords, _, t, dmg, _) in rows {
            if keywords & kw::INDESTRUCTIBLE != 0 && t > 0 && dmg >= 2 * t as u16 {
                self.bury(obj)?;
            }
        }
        Ok(())
    }

    /// [`M::DeathtouchSourceNotChecked`].
    fn deathtouch_unchecked(&mut self, rows: &[Row]) -> Result<(), Refusal> {
        if rows.iter().any(|r| r.2 & kw::DEATHTOUCH != 0) {
            for &(_, obj, keywords, _, _, dmg, _) in rows {
                if dmg > 0 && keywords & kw::INDESTRUCTIBLE == 0 {
                    self.bury(obj)?;
                }
            }
        }
        Ok(())
    }

    /// [`M::FirstStrikeVictimStrikesBack`]: a creature left the battlefield
    /// in this verb, so the strikers that are attacking take its printed
    /// power as damage.
    fn victim_strikes_back(&mut self, b: &super::Before, rows: &[Row]) {
        let n = self.n();
        let gone: Vec<(u16, u8)> = b
            .slots
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                zone::kind(s.zone, n) == ZoneKind::Battlefield && !rows.iter().any(|r| r.0 == *i)
            })
            .map(|(_, s)| (s.card, s.face))
            .collect();
        let power: i16 = gone.iter().map(|&(c, f)| self.prog.face(c, f).power).sum();
        if power <= 0 {
            return;
        }
        let strikers = kw::FIRST_STRIKE | kw::DOUBLE_STRIKE;
        for &(si, _, keywords, _, _, _, st) in rows {
            if keywords & strikers != 0 && st & status::ATTACKING != 0 {
                self.write_slot(si, |s| s.damage = s.damage.saturating_add(power as _));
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
        let rows = g.bf_rows();
        match self {
            M::IndestructibleDiesToOverkill => g.overkill_kills(&rows),
            M::DeathtouchSourceNotChecked => g.deathtouch_unchecked(&rows),
            M::FirstStrikeVictimStrikesBack => {
                g.victim_strikes_back(b, &rows);
                Ok(())
            }
        }
    }
}
