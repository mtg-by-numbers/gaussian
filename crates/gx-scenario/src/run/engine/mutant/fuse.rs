//! `gx-scenario::run::engine::mutant::fuse`: the wrong engines of fuse (CR
//! 702.102a-d, 608.2b). Three break the card table the engine reads
//! (`program::faces`), so the real `Resolve` handler runs on wrong halves;
//! `FuseFromAnyZone` is a fixture around the listing observation, since the
//! engine's listing never reaches a fused cast from outside a hand.

use crate::run::engine::{Game, Layout};
use gx_state::zone;
use gx_view::ce::part::{Program, split};

group! {
    Fuse;
    /// A fused split spell runs its right half's routine in the left half's
    /// place and the left's in the right's (CR 702.102d).
    FusedRightFirst,
    /// The fused spell has only its left half's mana value (CR 709.4d,
    /// 702.102b, 202.3d).
    FusedOneHalfChars,
    /// The fused cast is listed from any zone, not only a hand (CR 702.102a).
    FuseFromAnyZone,
    /// The left half reports no targets, so every target's dead bit is the
    /// right half's: one dead mask for both halves (CR 608.2b).
    FusedSharedDeadMask,
}

/// This group declares no rule-wide row: each wrong engine breaks one case of
/// a rule other scenarios cite for cases it leaves alone.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FusedRightFirst,
        &["702.102d"],
        &["fuse-a-fused-spell-pays-both-costs-and-resolves-left-then-right"],
    ),
    (
        M::FusedOneHalfChars,
        &["702.102b", "709.4d", "202.3d"],
        &["fuse-the-fused-spell-has-the-combined-mana-value"],
    ),
    (
        M::FuseFromAnyZone,
        &["702.102", "702.102a"],
        &["fuse-is-not-offered-from-a-graveyard"],
    ),
    (
        M::FusedSharedDeadMask,
        &["702.102d"],
        &["fuse-a-fused-spell-whose-left-target-is-illegal-still-resolves-its-right-half"],
    ),
];

/// Whether the wrong engine of `FuseFromAnyZone` lists the fused cast of the
/// card in slot `si` (`face` 0 in `mode` 2) from a zone that is not a hand.
pub(in crate::run::engine) fn lists_anywhere<G: Layout>(
    g: &mut Game<G>,
    si: usize,
    face: u8,
    mode: u8,
) -> bool {
    if g.mutation != super::Mutation::FuseFromAnyZone || face != 0 || mode != 2 {
        return false;
    }
    let n = g.n();
    let Some(s) = g.g.regions().slots.get(si).copied() else {
        return false;
    };
    g.prog.split_flags(s.card) & split::FUSE != 0 && !(0..n).any(|p| s.zone == zone::hand(p))
}
