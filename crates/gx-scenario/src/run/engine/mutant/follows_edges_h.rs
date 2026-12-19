// group: FollowsEdgesH + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_h`: edge mutants for
//! switch-off-only `follows` ids of the CR 702 keywords shadow and skulk
//! (issue #3481, PR 8). Each keeps the keyword on and breaks one boundary of
//! it, scoped to its real-Oracle scenario. The vigilance, haste and hexproof
//! edges are engine points in `cr_702_keyword_points`.

use super::hooks::Hooks;
use crate::run::engine::{Game, Layout};
use gx_core::legal::operand::Action;
use gx_core::legal::{class, class_of, operand};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::ce::part::Face;
use gx_view::chars::kw;
use gx_view::derive::Program;

group! {
    FollowsEdgesH;
    /// A creature with shadow may block a creature without it (CR 702.28b
    /// broken on the "only creatures with shadow" edge).
    ShadowBlockerMayBlockAny,
    /// A creature with skulk can't be blocked by a creature of equal power
    /// either (CR 702.118b broken on the "greater power" edge).
    SkulkBarsEqualPower,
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
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::ShadowBlockerMayBlockAny, "gx-core::control::combat"),
    (M::SkulkBarsEqualPower, "gx-core::control::combat"),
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
        }
    }
}

impl Hooks for M {
    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        g.edge_listed(self, want, found)
    }
}
