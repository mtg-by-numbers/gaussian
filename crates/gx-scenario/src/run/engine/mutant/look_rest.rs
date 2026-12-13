// group: LookRest + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::look_rest`: the wrong engines of the
//! count of the cards a look put into the graveyard (CR 608.2c, 401.4,
//! 614.6). Each reads the routine text of the look and its count and moves
//! the count to a wrong set, so the scenario fails on an `[expect]` fact.

use super::hooks::Hooks;

/// The scenario of the four cards, one legendary card taken: three counted.
const REST_ONLY: &str = "a-count-of-the-rest-of-a-look-leaves-out-the-card-taken";
/// The scenario of an instant and a sorcery card exiled instead.
const EXILED_INSTEAD: &str =
    "a-count-of-the-rest-of-a-look-leaves-out-cards-sent-to-exile-instead";

group! {
    LookRest;
    /// The count is of every card looked at, taken or not (CR 608.2c: "put
    /// into the graveyard this way" is the rest only).
    CountsLookedAt,
    /// The count is of the cards taken, the set the other move left.
    CountsTaken,
    /// The count is read before the move, so a card a replacement sent to
    /// exile instead is counted (CR 614.6, 400.7j).
    IgnoresReplacement,
}

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CountsLookedAt, &["401.4"], &[REST_ONLY]),
    (M::CountsTaken, &["401.4"], &[REST_ONLY]),
    (M::IgnoresReplacement, &["401.4"], &[EXILED_INSTEAD]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::CountsLookedAt, "gx-compile::routine::m1p_look"),
    (M::CountsTaken, "gx-compile::routine::m1p_look"),
    (M::IgnoresReplacement, "gx-compile::routine::m1p_look"),
];

pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        let (from, to) = match self {
            M::CountsLookedAt => (
                "SET_OP s1, s0, #3; MOVE_SET s0, #1, #0; MOVE_SET s1, #3, #0; COUNT_SET r2, s1, #0",
                "COUNT_SET r2, s1, #0; SET_OP s1, s0, #3; MOVE_SET s0, #1, #0; MOVE_SET s1, #3, #0",
            ),
            M::CountsTaken => ("COUNT_SET r2, s1, #0", "COUNT_SET r2, s0, #0"),
            M::IgnoresReplacement => (
                "MOVE_SET s1, #3, #0; COUNT_SET r2, s1, #0",
                "COUNT_SET r2, s1, #0; MOVE_SET s1, #3, #0",
            ),
        };
        t.contains(from).then(|| t.replace(from, to))
    }
}
