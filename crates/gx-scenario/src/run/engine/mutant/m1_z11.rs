//! `gx-scenario::run::engine::mutant::m1_z11`: the wrong engines of the
//! M1Z-11 lane (CR 508.7a, 506.4).
//!
//! Each breaks the declared-defender field the declaration wrote, after every
//! action, so the engine's own behaviour is what differs:
//!
//! - `AttackedUsesCurrentTarget`: the field follows the combat row's current
//!   target (the creature's present attack), so it is lost with the row and
//!   moves with a reselect (CR 508.7a: a reselected creature still attacked
//!   the player chosen at declaration). The attack-history trigger's scenario
//!   (M1Z-12) also kills it: a history count that read the live target would
//!   count a reselected attacker as not having attacked the watcher's seat.
//! - `AttackedClearedOnRemoval`: a creature that leaves combat loses the field
//!   (CR 506.4: removal from combat does not change whom it attacked).

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::facts::{self, ATTACKED_SEAT};

group! {
    M1Z11;
    AttackedUsesCurrentTarget,
    AttackedClearedOnRemoval,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none unscoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackedUsesCurrentTarget,
        &["508.7a", "508.6"],
        &[
            "a-creature-that-attacked-you-still-did-after-it-left-combat",
            "another-player-attacks-with-two-and-none-attacked-you",
        ],
    ),
    (
        M::AttackedClearedOnRemoval,
        &["508.7a", "508.6", "608.2i"],
        &["a-creature-that-attacked-you-still-did-after-it-left-combat"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackedUsesCurrentTarget, "gx-core::control::combat::declared"),
    (M::AttackedClearedOnRemoval, "gx-core::control::combat::declared"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): both rewrite the store after an action and read none of
/// its snapshots.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        let r = g.g.regions();
        let n = r.facts.len().min(r.slots.len());
        for i in 0..n {
            // The live attack row of slot `i` and the seat it targets now.
            let row = r.combatants.iter().take(r.combatants.len()).find(|c| {
                c.obj != 0 && gx_state::store::ObjRef::from_u32(c.obj).slot as usize == i
            });
            let word = r.facts[i];
            let held = facts::get(word, ATTACKED_SEAT);
            let want = match (self, row) {
                (M::AttackedUsesCurrentTarget, Some(c)) if c.target < 4 => u64::from(c.target) + 1,
                (M::AttackedUsesCurrentTarget, _) => 0,
                (M::AttackedClearedOnRemoval, None) => 0,
                _ => held,
            };
            if want != held {
                r.facts[i] = facts::put(word, ATTACKED_SEAT, want);
            }
        }
        Ok(())
    }
}
