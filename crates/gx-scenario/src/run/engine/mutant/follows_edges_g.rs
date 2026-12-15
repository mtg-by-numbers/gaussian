// group: FollowsEdgesG + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_g`: edge mutants for
//! switch-off-only `follows` ids of the CR 702 evasion keywords (issue #3481, PR 7). Each keeps the keyword on and breaks one
//! boundary of it, scoped to its real-Oracle scenario.

use super::hooks::Hooks;
use crate::run::engine::{Game, Layout};
use gx_core::legal::{class, class_of};
use gx_state::zone::{self, ZoneKind, status};
use gx_view::ce::part::Face;
use gx_view::chars::kw;
use gx_view::derive::Program;

/// Card-type bit of an artifact (`chars::types`).
const ARTIFACT: u16 = 1;
/// Colour bit of black (`Face::colours`).
const BLACK: u8 = 1 << 2;

group! {
    FollowsEdgesG;
    /// A creature with flying may not block a creature without it (CR 702.9b
    /// broken on the "with or without flying" edge).
    FlierBlocksOnlyFliers,
    /// A creature with reach and no flying may not block a flier (CR 702.17b
    /// broken on the "and/or reach" edge).
    ReachNeedsFlyingToBlockFlier,
    /// A creature with intimidate is blocked only by creatures that share a
    /// colour with it, artifacts included (CR 702.13b broken on the "artifact
    /// creatures" edge).
    IntimidateBlockedByColourOnly,
    /// A creature with fear is blocked only by artifact creatures, black
    /// ones included (CR 702.36b broken on the "and/or black" edge).
    FearBlockedByArtifactsOnly,
    /// A creature with horsemanship may not block a creature without it (CR
    /// 702.31b broken on the "with or without horsemanship" edge).
    RiderBlocksOnlyRiders,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FlierBlocksOnlyFliers,
        &["702.9b"],
        &["a-real-flier-may-block-a-creature-without-flying"],
    ),
    (
        M::ReachNeedsFlyingToBlockFlier,
        &["702.17b"],
        &["a-real-reach-creature-blocks-a-flier"],
    ),
    (
        M::IntimidateBlockedByColourOnly,
        &["702.13b"],
        &["a-real-intimidate-creature-is-blocked-by-an-artifact-creature"],
    ),
    (
        M::FearBlockedByArtifactsOnly,
        &["702.36b"],
        &["a-real-fear-creature-is-blocked-by-a-black-creature"],
    ),
    (
        M::RiderBlocksOnlyRiders,
        &["702.31b"],
        &["a-real-horsemanship-creature-may-block-a-creature-without-it"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::FlierBlocksOnlyFliers, "gx-core::control::combat"),
    (M::ReachNeedsFlyingToBlockFlier, "gx-core::control::combat"),
    (M::IntimidateBlockedByColourOnly, "gx-core::control::combat"),
    (M::FearBlockedByArtifactsOnly, "gx-core::control::combat"),
    (M::RiderBlocksOnlyRiders, "gx-core::control::combat"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl<G: Layout> Game<G> {
    /// The printed faces of the blocker a block code names and of the first
    /// attacking creature (attacker rows count the attacking slots in slot order).
    fn block_faces(&mut self, want: u32) -> Option<(Face, Face)> {
        if class_of(want) != class::BLOCK {
            return None;
        }
        let blocker = usize::from(gx_core::control::combat::split(want & 0x00ff_ffff).0);
        let n = self.n();
        let slots: Vec<(usize, u16, u8, u16)> = self
            .g
            .regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| zone::kind(s.zone, n) == ZoneKind::Battlefield)
            .map(|(i, s)| (i, s.card, s.face, s.status))
            .collect();
        let (_, c, f, _) = *slots.iter().find(|s| s.0 == blocker)?;
        let row = gx_core::control::combat::split(want & 0x00ff_ffff).1 as usize;
        let (_, ac, af, _) = *slots
            .iter()
            .filter(|s| s.3 & status::ATTACKING != 0)
            .nth(row)?;
        Some((self.prog.face(c, f), self.prog.face(ac, af)))
    }

    /// Whether the mutant `m` hides the block `want` that the engine lists.
    fn hides_block(&mut self, m: M, want: u32) -> bool {
        let Some((b, a)) = self.block_faces(want) else {
            return false;
        };
        let has = |f: &Face, k: u64| f.keywords & k != 0;
        match m {
            M::FlierBlocksOnlyFliers => has(&b, kw::FLYING) && !has(&a, kw::FLYING),
            M::ReachNeedsFlyingToBlockFlier => {
                has(&a, kw::FLYING) && has(&b, kw::REACH) && !has(&b, kw::FLYING)
            }
            M::IntimidateBlockedByColourOnly => {
                has(&a, kw::INTIMIDATE) && b.types & ARTIFACT != 0 && b.colours & a.colours == 0
            }
            M::FearBlockedByArtifactsOnly => {
                has(&a, kw::FEAR) && b.colours & BLACK != 0 && b.types & ARTIFACT == 0
            }
            M::RiderBlocksOnlyRiders => has(&b, kw::HORSEMANSHIP) && !has(&a, kw::HORSEMANSHIP),
        }
    }
}

impl Hooks for M {
    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        found && !g.hides_block(self, want)
    }
}
