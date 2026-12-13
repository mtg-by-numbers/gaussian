//! `gx-scenario::run::engine::mutant::m1p_reveal`: the wrong engines of the
//! M1P-3 lane: reveal until a card passes a filter, the found card cast free or
//! put into a zone, the revealed rest to the graveyard or the bottom (CR
//! 701.20a, 701.57a, 118.9). Each breaks one op of the routine as the engine
//! reads its text (`text`; the `regs` hook reaches only an `op` action, never
//! a card's routine), and only the scenario it names runs it.

use super::hooks::Hooks;

group! {
    M1pReveal;
    /// A `MOVE_SET` to the graveyard puts the cards into their owners' hands
    /// instead (a random bottom would need a tape): the revealed cards a reveal-until
    /// sends to the graveyard (CR 701.20a) reach the hand.
    RestToHand,
    /// The `REVEAL` of each card is skipped (the mask-less form is no op):
    /// reveal-until reveals nothing (CR 701.20a broken).
    RevealSkipped,
    /// A `CAST` of the found card pays its mana cost (the free flag is
    /// dropped): a discover cast with no mana in play cannot happen
    /// (CR 701.57a, 118.9 broken).
    CastNotFree,
    /// The found card that is not cast stays in exile instead of going to the
    /// hand (CR 701.57a broken).
    DeclinedStaysInExile,
    /// Each card a discover takes from the top goes to the graveyard instead
    /// of exile (CR 701.57a broken).
    ExiledToGraveyard,
    /// The discovered card's mana value is not kept: a later read of it is 0
    /// (CR 701.57c broken).
    FoundValueNotKept,
    /// A discover's computed number is not clamped at 0: a creature that died
    /// with toughness below 0 gives a negative limit, no card passes, and the
    /// whole library is exiled (CR 107.1b broken).
    DiscoverNegativeTakesTheLibrary,
    /// A discover's number is the value it had as the ability triggered (a
    /// constant 1 stands for it) and not the one read as it resolves (CR
    /// 608.2h broken).
    DiscoverReadsTheNumberAsItTriggers,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RestToHand,
        &["701.20a"],
        &["reveal-until-a-land-the-rest-to-the-graveyard"],
    ),
    (
        M::RevealSkipped,
        &["701.20a"],
        &["reveal-until-a-land-the-rest-to-the-graveyard"],
    ),
    (
        M::CastNotFree,
        &["701.57a"],
        &["discover-casts-or-keeps-the-found-card"],
    ),
    (
        M::DeclinedStaysInExile,
        &["701.57a"],
        &["discover-casts-or-keeps-the-found-card"],
    ),
    (
        M::ExiledToGraveyard,
        &["701.57a"],
        &["discover-casts-or-keeps-the-found-card"],
    ),
    (
        M::FoundValueNotKept,
        &["701.57c"],
        &["the-discovered-card-is-the-last-card-exiled"],
    ),
    (
        M::DiscoverNegativeTakesTheLibrary,
        &["701.57a"],
        &["a-real-dies-discover-below-zero-toughness-finds-mana-value-zero"],
    ),
    (
        M::DiscoverReadsTheNumberAsItTriggers,
        &["608.2h"],
        &["a-real-discover-reads-the-toughness-as-it-resolves-once-each-turn"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RestToHand, "gx-core::exec::sets"),
    (M::RevealSkipped, "gx-core::exec::library"),
    (M::CastNotFree, "gx-core::exec::sets::cast"),
    (M::DeclinedStaysInExile, "gx-core::exec::sets"),
    (M::ExiledToGraveyard, "gx-compile::routine::m1p_reveal"),
    (M::FoundValueNotKept, "gx-compile::routine::m1p_reveal"),
    (M::DiscoverNegativeTakesTheLibrary, "gx-compile::routine::m1p_reveal"),
    (M::DiscoverReadsTheNumberAsItTriggers, "gx-compile::routine::m1p_reveal"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {
    /// The routine's text as the wrong engine reads it: the one op each
    /// mutant breaks.
    fn text(self, t: &str) -> Option<String> {
        let (from, to) = match self {
            // The `REVEAL` of each card becomes a no-op of the same length.
            M::RevealSkipped => ("REVEAL r2, #255", "ADD r3, r3, #0"),
            // The rest to the graveyard: the hand instead.
            M::RestToHand => ("MOVE_SET s1, #3, #0", "MOVE_SET s1, #1, #0"),
            // The free flag dropped from the cast.
            M::CastNotFree => ("CAST s0, #1,", "CAST s0, #0,"),
            // The card not cast: exile (5) instead of the hand (1).
            M::DeclinedStaysInExile => ("MOVE_SET s0, #1, #0", "MOVE_SET s0, #5, #0"),
            // Each card taken: the graveyard (3) instead of exile (5).
            M::ExiledToGraveyard => ("TEST r2, #0, r1; MOVE r1, #5,", "TEST r2, #0, r1; MOVE r1, #3,"),
            // The found card's mana value: a constant 0 in its place.
            M::FoundValueNotKept => ("GET r2, r1, #3", "LOAD r2, #0"),
            // Wrong compiles of a real card (`toggle`), no text of a def.
            M::DiscoverNegativeTakesTheLibrary | M::DiscoverReadsTheNumberAsItTriggers => {
                return None;
            }
        };
        t.contains(from).then(|| t.replacen(from, to, 1))
    }
}

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for the text mutants, which break a def's routine).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DiscoverNegativeTakesTheLibrary => Some("discover-negative-takes-the-library"),
        M::DiscoverReadsTheNumberAsItTriggers => Some("discover-reads-the-number-as-it-triggers"),
        _ => None,
    }
}
