//! `gx-scenario::run::engine::mutant::aftermath`: the wrong engines of the
//! aftermath half of a split card (CR 702.127a). Each is a fixture around an
//! action or an expectation, never a game. The exile as the half leaves the
//! stack is an engine point (`cr_702_rest_points::AftermathToGraveyard`).

use super::hooks::Hooks;
use crate::run::engine::{Game, Layout};
use gx_state::zone;

group! {
    Aftermath;
    /// A hand offers the aftermath half too, so the second half of the card is
    /// cast from there (CR 702.127a).
    AftermathFromHand,
}

/// This group declares no rule-wide row: each wrong engine breaks one case of
/// a rule other scenarios cite for cases it leaves alone.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AftermathFromHand,
        &["702.127", "702.127a"],
        &["aftermath-from-a-hand-only-the-first-half-is-offered"],
    ),
];

/// The snapshot and hook plan: no snapshot, no lives, no `before` hook (the
/// listing hook reads the game as it is).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

/// Whether the wrong engine of `AftermathFromHand` lists casting the card in
/// slot `si` as `face` in `mode` from a hand: the second half, as a half.
pub(in crate::run::engine) fn hand_lists<G: Layout>(
    g: &mut Game<G>,
    si: usize,
    face: u8,
    mode: u8,
) -> bool {
    if g.mutation != super::Mutation::AftermathFromHand || face != 2 || mode != 1 {
        return false;
    }
    let n = g.n();
    g.g.regions()
        .slots
        .get(si)
        .is_some_and(|s| (0..n).any(|p| s.zone == zone::hand(p)))
}

impl Hooks for M {}
