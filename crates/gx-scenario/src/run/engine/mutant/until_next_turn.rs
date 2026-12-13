// group: UntilNextTurn + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::until_next_turn`: engine points for a
//! continuous effect that lasts until its controller's next turn (CR 611.2a,
//! 500.1). The first is a one-line wrong branch in `gx-view::ce::durations`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points"; a debug
//! build only). The second is an [`after`](Hooks::after) hook: the engine's
//! turn start asks only the seats with a record of their own, so the wrong
//! end is made from outside, as the record's end when any turn has begun.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::emit::dur;
use gx_state::event::{Event, EventKind};

group! {
    UntilNextTurn;
    /// The effect ends in the cleanup step of the turn it was made in, as an
    /// "until end of turn" one does (wrong, CR 611.2a, 500.1).
    UntilNextTurnEndsAtCleanup,
    /// The effect ends as the next turn of any seat begins, not its
    /// controller's (wrong, CR 500.1).
    UntilNextTurnEndsAnyTurn,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::UntilNextTurnEndsAtCleanup,
    "until-next-turn-ends-at-cleanup",
)];

/// Only the `after` hook of the second variant reads the log.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

const TURN_BEGIN: u8 = EventKind::TurnBegin as u8;

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::UntilNextTurnEndsAnyTurn || g.log.of(TURN_BEGIN) == b.turns {
            return Ok(());
        }
        let ends: Vec<usize> = {
            let r = g.g.regions();
            r.ce.iter()
                .enumerate()
                .filter(|&(k, rec)| {
                    r.ce_free
                        .get(k / 32)
                        .is_some_and(|w| w & (1 << (k % 32)) == 0)
                        && rec.dur_kind == dur::UNTIL_YOUR_NEXT_TURN
                })
                .map(|(k, _)| k)
                .collect()
        };
        for k in ends {
            g.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
        }
        Ok(())
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UntilNextTurnEndsAtCleanup,
        &["500.1"],
        &["a-real-until-your-next-turn-shrink-holds-through-three-turns"],
    ),
    (
        M::UntilNextTurnEndsAnyTurn,
        &["500.1"],
        &["a-real-until-your-next-turn-shrink-holds-through-three-turns"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntilNextTurnEndsAtCleanup, "gx-view::ce::durations"),
    (M::UntilNextTurnEndsAnyTurn, "gx-view::ce::durations"),
];
