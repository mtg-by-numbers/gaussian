// group: EngTurnHexproof + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_hexproof`: engine points for the
//! hexproof an effect gives a seat until end of turn (CR 702.11c, 611.2a). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngTurnHexproof;
    /// The hexproof the effect gave is never read: opponents may target the
    /// seat (wrong, CR 702.11c).
    TurnHexproofIgnored,
    /// A grant to one seat covers every seat (wrong, CR 702.11c, 611.2a).
    TurnHexproofAnySeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnHexproofIgnored, "turn-hexproof-ignored"),
    (M::TurnHexproofAnySeat, "turn-hexproof-any-seat"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const GRANTS: &str = "a-real-instant-gives-its-controller-and-permanents-hexproof-for-the-turn";
const GIFT: &str = "a-real-gift-spell-gives-hexproof-once-and-more-if-it-was-promised";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnHexproofIgnored, &["702.11c"], &[GRANTS, GIFT]),
    (M::TurnHexproofAnySeat, &["702.11c"], &[GRANTS, GIFT]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnHexproofIgnored, "gx-core::control::player_rules"),
    (M::TurnHexproofAnySeat, "gx-core::control::player_rules"),
];
