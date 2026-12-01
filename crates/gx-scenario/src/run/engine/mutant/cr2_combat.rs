//! `gx-scenario::run::engine::mutant::cr2_combat`: the wrong engines of the
//! wave-2 `combat` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

use super::super::{Game, Layout};
use gx_core::control::combat as cb;

group! {
    Cr2Combat;
    /// "Whenever a creature attacks" watches blocks instead (CR 508.1m, 508.3a).
    AttacksReadAsBlocks,
    /// "Whenever a creature you control attacks" watches every seat's
    /// attackers (CR 508.3c).
    AttacksYouReadAsAny,
    /// "Whenever a creature blocks" watches attacks instead (CR 509.1i, 509.3a).
    BlocksReadAsAttacks,
    /// "Whenever a creature deals combat damage" watches blocks instead (CR 510.3a).
    DamageReadAsBlocks,
    /// A creature declared against a seat attacks the first opponent
    /// instead, so only one seat is ever defending (CR 506.2, 506.2a).
    OnlyFirstOpponentDefends,
    /// A rules effect is applied with the layer-2 effects, before layer 4
    /// has changed what its objects are, not after every other effect
    /// (CR 613.11).
    RulesAppliedEarly,
    /// "Attacks each combat if able" is never made a requirement (CR 508.1d).
    MustAttackDropped,
    /// "Attacks each combat if able" reads as "can't attack" (CR 508.1d, 508.1c).
    MustAttackAsCant,
    /// A goad requires the creature to attack but not to avoid its goader
    /// (CR 701.15b).
    GoadAvoidsNoOne,
    /// A goad never ends: it is indefinite, not until its controller's
    /// next turn (CR 701.15a).
    GoadNeverEnds,
    /// A goad requires nothing: the creature need not attack at all
    /// (CR 701.15b).
    GoadRequiresNothing,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::AttacksReadAsBlocks, &["508.1m", "508.2a", "508.2b", "508.3a"]),
    (M::AttacksYouReadAsAny, &["508.3c", "508.3"]),
    (M::BlocksReadAsAttacks, &["509.1i", "509.2a", "509.3a", "509.3"]),
    (M::OnlyFirstOpponentDefends, &["506.2", "506.2a", "802.4", "806.1"]),
    (M::DamageReadAsBlocks, &["510.3a", "603.2a"]),
    (M::RulesAppliedEarly, &["613.11"]),
    (M::MustAttackDropped, &["508.1d"]),
    (M::MustAttackAsCant, &["508.1d"]),
    // Each claims only the ids all of whose scenarios it fails: with its
    // goader the one player left a goaded creature has no one to avoid, so
    // 701.15b's scenarios fall to `GoadRequiresNothing` alone.
    (M::GoadAvoidsNoOne, &["701.15c"]),
    (M::GoadNeverEnds, &["701.15", "701.15a"]),
    (M::GoadRequiresNothing, &["701.15b"]),
];

impl super::hooks::Hooks for M {
    fn attack<G: Layout>(self, g: &Game<G>, seat: u8, slot: u16, t: u32) -> (u16, u32) {
        match self {
            M::OnlyFirstOpponentDefends if t < cb::TARGET_OBJ => {
                let first = (0..g.seats).find(|&s| s != seat).map_or(t, u32::from);
                (slot, first)
            }
            _ => (slot, t),
        }
    }
}
