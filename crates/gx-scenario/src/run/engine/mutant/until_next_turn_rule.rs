// group: UntilNextTurnRule + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::until_next_turn_rule`: engine points for a
//! player rule that lasts until its player's next turn (CR 611.2a, 500.1,
//! 702.11c), and for an effect for a player's next combat phase (CR 611.2a, 511.3). A variant is a one-line wrong branch in `gx-core` or `gx-view` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    UntilNextTurnRule;
    /// The rule ends in the cleanup step of the turn it was given in, as a
    /// rule for the turn does (wrong, CR 611.2a, 500.1).
    UntilNextTurnRuleEndsAtCleanup,
    /// The rule is not ended when its player's next turn begins (wrong, CR 500.1).
    UntilNextTurnRuleNeverEnds,
    /// An effect for a player's next combat phase takes anyone's (wrong, CR 611.2a).
    NextCombatIsAnyones,
    /// It is for the combat phase of the player who had the creature as it was made (wrong, CR 611.2a, 109.4).
    NextCombatStaysWithItsFirstPlayer,
    /// It takes the combat phase it was made in (wrong, CR 611.2a).
    NextCombatIsThisOne,
    /// It ends with the turn it was made in (wrong, CR 611.2a, 514.2).
    NextCombatIsThisTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::UntilNextTurnRuleEndsAtCleanup,
        "until-next-turn-rule-ends-at-cleanup",
    ),
    (
        M::UntilNextTurnRuleNeverEnds,
        "until-next-turn-rule-never-ends",
    ),
    (M::NextCombatIsAnyones, "next-combat-is-anyones"),
    (M::NextCombatStaysWithItsFirstPlayer, "next-combat-stays-with-its-first-player"),
    (M::NextCombatIsThisOne, "next-combat-is-this-one"),
    (M::NextCombatIsThisTurn, "next-combat-is-this-turn"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const HOLDS: &str = "a-real-hexproof-until-your-next-turn-holds-through-three-turns";
const ENDS: &str = "a-real-hexproof-until-your-next-turn-ends-as-your-turn-begins";

const TAKEN: &str = "a-real-order-to-attack-is-for-the-combat-of-the-player-who-has-the-creature-by-then";
const MADE_IN: &str = "a-real-order-to-attack-made-in-a-players-combat-is-for-the-next-one";
const SECOND: &str = "a-real-order-to-attack-is-for-the-second-combat-of-the-turn-it-was-made-in";
const LATER: &str = "a-real-order-to-attack-made-after-a-combat-is-for-the-next-turns-player";
const ITS_OWN: &str = "a-real-order-to-attack-is-for-the-next-combat-of-that-player-and-no-other";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::UntilNextTurnRuleEndsAtCleanup, &["500.1"], &[HOLDS]),
    (M::UntilNextTurnRuleNeverEnds, &["500.1"], &[ENDS]),
    (M::NextCombatIsAnyones, &["611.2a"], &[ITS_OWN]),
    (M::NextCombatStaysWithItsFirstPlayer, &["611.2a"], &[TAKEN]),
    (M::NextCombatIsThisOne, &["611.2a"], &[MADE_IN, SECOND]),
    (M::NextCombatIsThisTurn, &["611.2a"], &[ITS_OWN, LATER]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntilNextTurnRuleEndsAtCleanup, "gx-core::control::step"),
    (M::UntilNextTurnRuleNeverEnds, "gx-core::control::step"),
    (M::NextCombatIsAnyones, "gx-view::ce::durations"),
    (
        M::NextCombatStaysWithItsFirstPlayer,
        "gx-view::ce::durations",
    ),
    (M::NextCombatIsThisOne, "gx-view::ce::durations"),
    (M::NextCombatIsThisTurn, "gx-view::ce::durations"),
];
