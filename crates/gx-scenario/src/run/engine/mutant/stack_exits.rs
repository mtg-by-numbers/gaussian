//! `gx-scenario::run::engine::mutant::stack_exits`: the wrong engines of how
//! an object leaves the stack (CR 702.34a). A fixture, never a game.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, Pos};
use std::any::Any;

group! {
    StackExits;
    /// The exile a spell cast with flashback or as an aftermath half owes (CR
    /// 702.34a, 702.127a) is skipped when an effect's `MOVE` takes the spell off the stack: it goes where the
    /// effect says. The fixture names the moving spell `@bounce`.
    GraveyardCastExitByMove,
}

/// This group's wrong engines: claim-scoped only (a rule-wide row would try
/// the wrong engine on every scenario that cites 702.34a).
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::GraveyardCastExitByMove,
    &["702.34a", "702.127a"],
    &[
        "a-flashback-spell-returned-to-hand-is-exiled",
        "aftermath-spell-returned-to-its-owners-hand-is-exiled",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::GraveyardCastExitByMove, "gx-core::exec")];

/// The snapshot and hook plan: the slots before the action, no lives, no
/// `before` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl Hooks for M {
    /// `GraveyardCastExitByMove`: a spell cast from a graveyard that an
    /// effect moved off the stack (the `@bounce` fixture's routine) is in its
    /// owner's hand, not exile.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if !g.handles.contains_key("bounce") {
            return Ok(());
        }
        let n = g.n();
        let (stack, exile) = (zone::stack(n), zone::exile(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            if old.zone == stack && now.zone == exile && (old.cast_as == 8 || old.cast_as == 11) {
                let to = zone::hand(usize::from(now.owner()));
                g.move_slot_dirty(i, now.zone, to, Pos::Top)?;
            }
        }
        Ok(())
    }
}
