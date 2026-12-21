// group: EngTurnFlash + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_flash`: engine points for the
//! flash an effect gives a seat for the turn and the hand size it lifts for the
//! rest of the game (CR 601.3e, 402.2, 611.2a). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns
//! the `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngTurnFlash;
    /// The flash the effect gave is never read (wrong, CR 601.3e).
    TurnFlashIgnored,
    /// A grant for spells of one type covers every spell (wrong, CR 601.3e).
    TurnFlashAnyType,
    /// A rule for the rest of the game ends with the turn (wrong, CR 611.2a).
    GameRuleEndsWithTurn,
    /// A rule whose spell moved before it resolved gives nothing (wrong, CR 400.7, 611.2a).
    GrantRuleOwnerLeft,
    /// Only a permanent's rule opens a listing's shut window, so a grant whose
    /// source has left is never read there (wrong, CR 601.3e, 611.2a).
    TurnFlashNeedsAPermanent,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnFlashIgnored, "turn-flash-ignored"),
    (M::TurnFlashAnyType, "turn-flash-any-type"),
    (M::GameRuleEndsWithTurn, "game-rule-ends-with-turn"),
    (M::GrantRuleOwnerLeft, "grant-rule-owner-left"),
    (M::TurnFlashNeedsAPermanent, "turn-flash-needs-a-permanent"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const FLASH: &str = "a-real-land-gives-its-controller-flash-for-the-turn";
const TYPED: &str = "a-real-land-gives-creature-spells-flash-for-the-turn";
const MOVED: &str = "a-real-sorcery-that-exiles-itself-first-still-lifts-the-hand-size";
const HAND: &str = "a-real-sorcery-lifts-the-hand-size-for-the-rest-of-the-game";
const SPENT: &str = "a-real-sacrificed-land-gives-flash-to-a-hybrid-creature-in-the-upkeep";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnFlashIgnored, &["601.3e"], &[FLASH, TYPED]),
    (M::TurnFlashAnyType, &["601.3e"], &[TYPED]),
    (M::GameRuleEndsWithTurn, &["402.2"], &[HAND, MOVED]),
    (M::GrantRuleOwnerLeft, &["402.2"], &[MOVED]),
    (M::TurnFlashNeedsAPermanent, &["601.3e"], &[SPENT]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnFlashIgnored, "gx-core::control::cast"),
    (M::TurnFlashAnyType, "gx-core::control::cast"),
    (M::GameRuleEndsWithTurn, "gx-core::exec"),
    (M::GrantRuleOwnerLeft, "gx-core::exec"),
    (M::TurnFlashNeedsAPermanent, "gx-core::control::cast"),
];
