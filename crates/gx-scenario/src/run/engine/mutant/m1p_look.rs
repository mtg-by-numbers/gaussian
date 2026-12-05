//! `gx-scenario::run::engine::mutant::m1p_look`: the wrong engines of the
//! M1P-2 lane (looking at the top of a library and arranging it, CR 701.20a,
//! 701.20e). Each reads the routine text of a look and changes one op, so
//! the scenario of that look fails on an `[expect]` fact.

use super::hooks::Hooks;

/// The scenario stem of the look that keeps the rest on top.
const KEEP_ON_TOP: &str = "look-at-the-top-and-keep-the-rest-on-top";
/// The scenario stem of the look that sends the rest to the graveyard.
const TO_GRAVEYARD: &str = "reveal-the-top-x-put-any-number-the-rest-to-the-graveyard";
/// The scenario stem of the reveal whose passing card must be taken.
const MUST_TAKE: &str = "a-revealed-top-card-that-passes-must-be-taken";

group! {
    M1pLook;
    /// The cards not taken are put on the bottom of the library in a random
    /// order, not left on top (CR 701.20e: a look leaves what it does not
    /// move where it was).
    RestToBottom,
    /// The cards not taken are exiled instead of going to the graveyard
    /// (CR 701.20a).
    RestExiled,
    /// Any number of cards taken is at most one (CR 701.20a).
    TakeAtMostOne,
    /// The number of cards looked at ignores X: one card (CR 701.20a, 107.3).
    LookAtOneCard,
    /// Only the taken cards are revealed: each card from the top is looked
    /// at by its player instead (CR 701.20a: every revealed card is shown to
    /// all players).
    RevealOnlyTaken,
    /// The take of a revealed card that passes is a "may": none or one
    /// (CR 701.20a, the card's own instruction).
    TakeNotMandatory,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::RestToBottom, &["701.20e"], &[KEEP_ON_TOP]),
    (M::RestExiled, &["701.20a"], &[TO_GRAVEYARD]),
    (M::TakeAtMostOne, &["701.20a"], &[TO_GRAVEYARD]),
    (M::LookAtOneCard, &["701.20a"], &[TO_GRAVEYARD]),
    (M::RevealOnlyTaken, &["701.20a"], &[TO_GRAVEYARD]),
    (M::TakeNotMandatory, &["701.20a"], &[MUST_TAKE]),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RestToBottom, "gx-compile::routine::m1p_look"),
    (M::RestExiled, "gx-compile::routine::m1p_look"),
    (M::TakeAtMostOne, "gx-compile::routine::m1p_look"),
    (M::LookAtOneCard, "gx-compile::routine::m1p_look"),
    (M::RevealOnlyTaken, "gx-compile::routine::m1p_look"),
    (M::TakeNotMandatory, "gx-compile::routine::m1p_look"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): only the routine text hook, no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        let (from, to) = match self {
            M::RestToBottom if t.starts_with("TAKE_TOP s1, ctx.controller, #1;") => {
                ("; RET", "; MOVE_SET s1, #1024, #0; RET")
            }
            M::RestExiled => ("MOVE_SET s1, #3, #0", "MOVE_SET s1, #5, #0"),
            M::TakeAtMostOne => ("LOAD r1, #33023", "LOAD r1, #32769"),
            M::LookAtOneCard => (
                "TAKE_TOP s1, ctx.controller, ctx.x",
                "TAKE_TOP s1, ctx.controller, #1",
            ),
            M::RevealOnlyTaken => (
                "FOR_EACH_IN r0, s1, #5; REVEAL r0, #255",
                "FOR_EACH_IN r0, s1, #5; LOOK_AT r0, ctx.controller",
            ),
            M::TakeNotMandatory => ("LOAD r2, #33025", "LOAD r2, #32769"),
            _ => return None,
        };
        t.contains(from).then(|| t.replace(from, to))
    }
}
