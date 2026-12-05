//! `gx-scenario::run::engine::mutant::aftermath`: the wrong engines of the
//! aftermath half of a split card (CR 702.127a). Each is a fixture around an
//! action or an expectation, never a game.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, Pos};
use std::any::Any;

/// The cast-as mode of a spell cast as an aftermath half
/// (`gx_core::control::cast::origin::AFTERMATH`, CR 702.127a).
const AFTERMATH: u8 = 11;

group! {
    Aftermath;
    /// A spell cast as an aftermath half that leaves the stack goes to its
    /// owner's graveyard, not to exile (CR 702.127a).
    AftermathToGraveyard,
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
        M::AftermathToGraveyard,
        &["702.127a", "701.6a"],
        &[
            "aftermath-half-is-cast-from-the-graveyard-and-exiled-as-it-resolves",
            "aftermath-countered-spell-is-exiled",
            "aftermath-copy-of-a-spell-is-not-exiled",
            "aftermath-spell-returned-to-its-owners-hand-is-exiled",
        ],
    ),
    (
        M::AftermathFromHand,
        &["702.127", "702.127a"],
        &["aftermath-from-a-hand-only-the-first-half-is-offered"],
    ),
];

/// The snapshot and hook plan: the slots before the action, no lives, no
/// `before` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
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

impl Hooks for M {
    /// `AftermathToGraveyard`: a spell cast as an aftermath half that left the
    /// stack for exile lies in its owner's graveyard instead.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::AftermathToGraveyard {
            return Ok(());
        }
        let n = g.n();
        let (stack, exile) = (zone::stack(n), zone::exile(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.zone == stack && now.zone == exile && old.cast_as == AFTERMATH {
                let to = zone::graveyard(usize::from(now.owner()));
                g.move_slot_dirty(i, now.zone, to, Pos::Top)?;
            }
        }
        Ok(())
    }
}
