// group: EngTurnGrave + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_grave`: engine points for the
//! permission an effect gives its controller to cast spells from their
//! graveyard for the turn (CR 601.3, 611.2a, 611.2c, 205.3m, 514.2, 702.73a).
//! A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngTurnGrave;
    /// The turn graveyard cast rule is never read (wrong, CR 601.3, 611.2a).
    TurnGraveCastIgnored,
    /// A subtype-filtered turn graveyard cast rule matches every spell (wrong,
    /// CR 601.3, 205.3m).
    TurnGraveCastAnySubtype,
    /// A subtype-filtered turn graveyard cast rule ignores changeling (wrong,
    /// CR 702.73a).
    TurnGraveCastNoChangeling,
    /// A turn graveyard cast rule applies to every seat, not only its
    /// controller (wrong, CR 601.3, 109.5).
    TurnGraveCastAnySeat,
    /// A turn graveyard cast rule lists the printed face of a card alone, no half and no Adventure
    /// (wrong, CR 709.3, 716.3, 712.8b).
    TurnRuleListsPrintedFace,
    /// A turn graveyard cast rule survives the turn sweep into the next turn
    /// (wrong, CR 611.2a, 514.2).
    GraveCastSurvivesTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnGraveCastIgnored, "turn-grave-cast-ignored"),
    (M::TurnGraveCastAnySubtype, "turn-grave-cast-any-subtype"),
    (M::TurnGraveCastNoChangeling, "turn-grave-cast-no-changeling"),
    (M::TurnGraveCastAnySeat, "turn-grave-cast-any-seat"),
    (
        M::TurnRuleListsPrintedFace,
        "turn-rule-lists-the-printed-face",
    ),
    (M::GraveCastSurvivesTurn, "turn-grave-cast-survives-turn"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const WALKER: &str =
    "a-real-planeswalker-lets-you-cast-zombie-spells-from-your-graveyard-this-turn";

const ADVENTURER: &str = "a-rule-for-zombie-spells-covers-the-creature-and-not-its-adventure";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnGraveCastIgnored, &["601.3"], &[WALKER]),
    (M::TurnGraveCastAnySubtype, &["601.3", "601.3e"], &[WALKER, ADVENTURER]),
    (M::TurnGraveCastNoChangeling, &["601.3"], &[WALKER]),
    (M::TurnGraveCastAnySeat, &["601.3"], &[WALKER]),
    (
        M::TurnRuleListsPrintedFace,
        &["601.3e"],
        &["a-real-room-lets-every-face-be-cast-from-the-graveyard-this-turn"],
    ),
    (M::GraveCastSurvivesTurn, &["601.3"], &[WALKER]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnGraveCastIgnored, "gx-core::control::cast::origin"),
    (M::TurnGraveCastAnySubtype, "gx-core::control::cast::origin"),
    (M::TurnGraveCastNoChangeling, "gx-core::control::cast::origin"),
    (M::TurnGraveCastAnySeat, "gx-core::control::cast::origin"),
    (
        M::TurnRuleListsPrintedFace,
        "gx-core::control::cast::origin",
    ),
    (M::GraveCastSurvivesTurn, "gx-core::control::activate::costs"),
];
