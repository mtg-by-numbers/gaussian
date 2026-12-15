// group: FollowsEdgesH + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_h`: edge mutants for
//! switch-off-only `follows` ids of the CR 702 keywords shadow, skulk,
//! vigilance and haste (issue #3481, PR 8). Each keeps the keyword on and
//! breaks one boundary of it, scoped to its real-Oracle scenario.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::legal::operand::Action;
use gx_core::legal::{class, class_of, operand};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::ce::part::Face;
use gx_view::chars::kw;
use gx_view::derive::Program;
use std::any::Any;

/// Card-type bit of a creature (`gx_prog::subtype_kinds::ty`).
const CREATURE: u16 = gx_prog::subtype_kinds::ty::CREATURE;

group! {
    FollowsEdgesH;
    /// A creature with shadow may block a creature without it (CR 702.28b
    /// broken on the "only creatures with shadow" edge).
    ShadowBlockerMayBlockAny,
    /// A creature with skulk can't be blocked by a creature of equal power
    /// either (CR 702.118b broken on the "greater power" edge).
    SkulkBarsEqualPower,
    /// Only the first attacker with vigilance stays untapped, the ones
    /// declared after it tap (CR 702.20b broken on the "creatures" edge).
    VigilanceSparesOnlyTheFirstAttacker,
    /// A tapped creature with haste is offered as an attacker (CR 702.10b
    /// broken on the "haste lifts only sickness" edge).
    HasteAttackerMayBeTapped,
    /// A tapped creature with haste is offered its {T} ability (CR 702.10c
    /// broken on the "haste lifts only sickness" edge).
    HasteTapCostPaidWhileTapped,
    /// A creature with hexproof can't be the target of its own controller's
    /// spells either (CR 702.11b broken on the "an opponent controls" edge).
    HexproofBlocksItsController,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShadowBlockerMayBlockAny,
        &["702.28b"],
        &["a-real-shadow-creature-cannot-block-a-creature-without-shadow"],
    ),
    (
        M::SkulkBarsEqualPower,
        &["702.118b"],
        &["a-real-skulk-creature-is-blocked-by-an-equal-power-creature"],
    ),
    (
        M::VigilanceSparesOnlyTheFirstAttacker,
        &["702.20b"],
        &["a-real-vigilance-creatures-attacking-together-stay-untapped"],
    ),
    (
        M::HasteAttackerMayBeTapped,
        &["702.10b"],
        &["a-real-haste-creature-that-is-tapped-cannot-attack"],
    ),
    (
        M::HasteTapCostPaidWhileTapped,
        &["702.10c"],
        &["a-real-haste-creature-that-is-tapped-cannot-pay-tap"],
    ),
    (
        M::HexproofBlocksItsController,
        &["702.11b"],
        &["a-real-hexproof-creature-is-targeted-by-its-controller"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::ShadowBlockerMayBlockAny, "gx-core::control::combat"),
    (M::SkulkBarsEqualPower, "gx-core::control::combat"),
    (M::VigilanceSparesOnlyTheFirstAttacker, "gx-core::control::combat"),
    (M::HasteAttackerMayBeTapped, "gx-core::control::combat"),
    (M::HasteTapCostPaidWhileTapped, "gx-core::control::activate"),
    (M::HexproofBlocksItsController, "gx-core::control::target"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// The printed faces of the blocker a block code names and of the attacker
    /// it blocks (attacker rows count the attacking slots in slot order).
    fn pair_faces(&mut self, want: u32) -> Option<(Face, Face)> {
        let n = self.n();
        let Action::Block { slot, attacker_row } = operand::decode(want) else {
            return None;
        };
        let slots: Vec<(usize, u16, u8, u16)> = self
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| zone::kind(s.zone, n) == ZoneKind::Battlefield)
            .map(|(i, s)| (i, s.card, s.face, s.status))
            .collect();
        let (_, c, f, _) = *slots.iter().find(|s| s.0 == usize::from(slot))?;
        let (_, ac, af, _) = *slots
            .iter()
            .filter(|s| s.3 & status::ATTACKING != 0)
            .nth(attacker_row as usize)?;
        Some((self.prog.face(c, f), self.prog.face(ac, af)))
    }

    /// The printed face and status of the battlefield object in `slot`.
    fn bf_face(&mut self, slot: u16) -> Option<(Face, u16)> {
        let n = self.n();
        let s = *self.g.regions().slots.get(usize::from(slot))?;
        (zone::kind(s.zone, n) == ZoneKind::Battlefield)
            .then(|| (self.prog.face(s.card, s.face), s.status))
    }

    /// What the mutant `m` makes of the legal listing's answer for `want`.
    fn edge_listed(&mut self, m: M, want: u32, found: bool) -> bool {
        match m {
            M::ShadowBlockerMayBlockAny => {
                found
                    || (class_of(want) == class::BLOCK
                        && self.pair_faces(want).is_some_and(|(b, a)| {
                            b.keywords & kw::SHADOW != 0 && a.keywords & kw::SHADOW == 0
                        }))
            }
            M::SkulkBarsEqualPower => {
                found
                    && !(class_of(want) == class::BLOCK
                        && self.pair_faces(want).is_some_and(|(b, a)| {
                            a.keywords & kw::SKULK != 0 && b.power == a.power
                        }))
            }
            M::HasteAttackerMayBeTapped => {
                found
                    || match operand::decode(want) {
                        Action::Attack { slot, .. } => self.tapped_haste(slot),
                        _ => false,
                    }
            }
            M::HasteTapCostPaidWhileTapped => {
                found
                    || match operand::decode(want) {
                        Action::Activate { slot, .. } => self.tapped_haste(slot),
                        _ => false,
                    }
            }
            M::HexproofBlocksItsController => {
                found && !(class_of(want) == class::CAST && self.only_hexproof_creatures())
            }
            M::VigilanceSparesOnlyTheFirstAttacker => found,
        }
    }

    /// Whether the battlefield holds creatures and each has hexproof.
    fn only_hexproof_creatures(&mut self) -> bool {
        let n = self.n();
        let slots: Vec<(u16, u8)> = self
            .g
            .regions()
            .slots
            .iter()
            .filter(|s| zone::kind(s.zone, n) == ZoneKind::Battlefield)
            .map(|s| (s.card, s.face))
            .collect();
        let faces: Vec<Face> = slots
            .into_iter()
            .map(|(c, f)| self.prog.face(c, f))
            .filter(|f| f.types & CREATURE != 0)
            .collect();
        !faces.is_empty() && faces.iter().all(|f| f.keywords & kw::HEXPROOF != 0)
    }

    /// Whether the permanent in `slot` has haste and is tapped.
    fn tapped_haste(&mut self, slot: u16) -> bool {
        self.bf_face(slot)
            .is_some_and(|(f, st)| f.keywords & kw::HASTE != 0 && st & status::TAPPED != 0)
    }
}

impl Hooks for M {
    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        g.edge_listed(self, want, found)
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::VigilanceSparesOnlyTheFirstAttacker {
            return Ok(());
        }
        let attacking: Vec<usize> = g
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.status & status::ATTACKING != 0)
            .map(|(i, _)| i)
            .collect();
        // A creature with vigilance declared while another attacker already
        // is declared taps.
        let others = b.slots.iter().any(|s| s.status & status::ATTACKING != 0);
        for si in attacking {
            let was = b.slots.get(si).map_or(0, |s| s.status);
            if others
                && was & status::ATTACKING == 0
                && g.bf_face(si as u16)
                    .is_some_and(|(f, _)| f.keywords & kw::VIGILANCE != 0)
            {
                g.write_slot(si, |s| s.status |= status::TAPPED);
            }
        }
        Ok(())
    }
}
