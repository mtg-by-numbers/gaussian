//! `gx-core::control::combat::block::evasion_points`: the engine points of
//! the evasion keywords' block check ([`super::pairs::evasion_allows`]), each
//! a cold wrong branch that is a constant `false` in release builds. Moved out
//! of `pairs` unchanged.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Flow"; D16.

use super::super::{Unit, kw};

/// Engine points (CR 702.31b, 702.36b): horsemanship read as shadow, or fear
/// read as "black creatures only". Debug builds only.
#[cold]
pub(super) fn horse_point() -> bool {
    gx_state::mutant::on("horsemanship-blocks-only-riders")
}

/// See [`horse_point`].
#[cold]
pub(super) fn fear_point() -> bool {
    gx_state::mutant::on("fear-black-only")
}

/// Engine point (CR 702.36b): fear read as "artifact creatures only", so a
/// black creature that is no artifact may not block. Debug builds only.
#[cold]
pub(super) fn fear_artifact_point() -> bool {
    gx_state::mutant::on("fear-artifact-only")
}

/// Engine point (CR 702.9b): wrong, a creature with flying can block only a
/// creature with flying. Debug builds only.
#[cold]
pub(super) fn flier_point() -> bool {
    gx_state::mutant::on("flier-blocks-only-fliers")
}

/// Whether `u` has flying as the block check reads it. Engine point
/// (CR 111.3, 702.9b): wrong, a token's flying is unread, so a token flier is
/// blocked by any creature and blocks no flier. Debug builds only.
#[inline(always)]
pub(super) fn flies(u: &Unit) -> bool {
    u.any(kw::FLYING)
        && !(gx_state::mutant::LIVE
            && u.status & gx_state::zone::status::TOKEN != 0
            && gx_state::mutant::on("token-flying-unread-in-blocks"))
}

/// Engine point (CR 702.17b): wrong, reach without flying blocks no flier.
/// Debug builds only.
#[cold]
pub(super) fn reach_point() -> bool {
    gx_state::mutant::on("reach-needs-flying")
}

/// Engine point (CR 702.13b): wrong, an intimidate creature is blocked only
/// by a creature that shares a colour with it, no artifact. Debug builds only.
#[cold]
pub(super) fn intimidate_colour_point() -> bool {
    gx_state::mutant::on("intimidate-colour-only")
}

/// Engine point (CR 702.13b): wrong, intimidate read as fear (an artifact or
/// a black creature blocks it). Debug builds only.
#[cold]
pub(super) fn intimidate_fear_point() -> bool {
    gx_state::mutant::on("intimidate-read-as-fear")
}

/// Engine point (CR 702.16j): wrong, protection from everything stops no
/// block, only the colour protections do. Debug builds only.
#[cold]
pub(super) fn everything_point() -> bool {
    gx_state::mutant::on("everything-protection-lets-blocks")
}

/// Engine points (CR 702.28a, 702.28b): wrong, shadow is no evasion (a
/// creature without it blocks a shadow creature), or a shadow creature may
/// block a creature without shadow. Debug builds only.
#[cold]
pub(super) fn shadow_point(a: &Unit, b: &Unit) -> bool {
    (gx_state::mutant::on("shadow-blocked-by-any") && a.any(kw::SHADOW))
        || (gx_state::mutant::on("shadow-blocker-blocks-any") && b.any(kw::SHADOW))
}

/// The attacker and the blocker `(a, b)` an evasion keyword's check reads,
/// or `(b, a)` when `on`, an engine point (CR 702.9, 702.13, 702.31,
/// 702.118; wrong): the keyword is read on the blocker, not the attacker, so
/// a creature without it blocks one that has it. Debug builds only.
#[inline(always)]
pub(super) fn sides<'u>(on: bool, a: &'u Unit, b: &'u Unit) -> (&'u Unit, &'u Unit) {
    if on { (b, a) } else { (a, b) }
}
