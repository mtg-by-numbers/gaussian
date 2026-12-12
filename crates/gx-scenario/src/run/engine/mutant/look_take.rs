// group: LookTake + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::look_take`: the wrong engines of "look at
//! the top cards, take some, put the rest somewhere" (CR 701.20a, 701.20e,
//! 608.2d, 401.4). Each reads the routine text of the look and changes one
//! op, so the scenario of that look fails on an `[expect]` fact.

use super::hooks::Hooks;

/// The scenario of the look of four that takes one.
const ONE_OF_FOUR: &str = "look-take-one-of-four-rest-to-the-graveyard";

group! {
    LookTake;
    /// A mandatory take offers `done` first: the choice's minimum is none
    /// (CR 608.2d: "put one of them" is not "you may").
    LookTakeMaySkip,
    /// The cards not taken are revealed before they go to the graveyard
    /// (CR 701.20e: a look shows the cards to the player who looks only).
    LookRestShown,
}

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LookTakeMaySkip, &["401.4"], &[ONE_OF_FOUR]),
    (M::LookRestShown, &["401.4"], &[ONE_OF_FOUR]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::LookTakeMaySkip, "gx-compile::routine::m1p_look"),
    (M::LookRestShown, "gx-compile::routine::m1p_look"),
];

pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        let (from, to) = match self {
            M::LookTakeMaySkip => ("LOAD r1, #33025", "LOAD r1, #32769"),
            M::LookRestShown => (
                "MOVE_SET s1, #3, #0",
                "BATCH_OPEN; FOR_EACH_IN r0, s1, #14; REVEAL r0, #255; NEXT #11; BATCH_CLOSE; \
                 MOVE_SET s1, #3, #0",
            ),
        };
        t.contains(from).then(|| t.replace(from, to))
    }
}
