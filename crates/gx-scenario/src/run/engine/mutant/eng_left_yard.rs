// group: EngLeftYard + HOMES + SCOPED + POINTS
//! Engine points for the this-turn cards-left-graveyard tally (CR 404.1,
//! 603.10a, 601.2a, 108.2b). Compiled in a debug build only.

group! {
    EngLeftYard;
    /// A `ZoneMove` out of a graveyard is not tallied (CR 603.10a, 404.1).
    UntalliedMove,
    /// A token ceasing to exist in a graveyard counts as a card (CR 108.2b).
    CountsTokens,
    /// A card leaving a graveyard counts for the mover, not owner (CR 404.1).
    ReadsMover,
    /// A committed spell cast from a graveyard is not tallied (CR 601.2a).
    SkipsCast,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UntalliedMove, "left-yard-untallied"),
    (M::CountsTokens, "left-yard-counts-tokens"),
    (M::ReadsMover, "left-yard-reads-mover"),
    (M::SkipsCast, "left-yard-skips-cast"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SCN: &str = "a-card-leaving-your-graveyard-this-turn-enables-trigger-and-reduction";

/// Claim-scoped engine points: CR ids and scenario stem each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::UntalliedMove, &["603.4"], &[SCN]),
    (M::CountsTokens, &["603.4"], &[SCN]),
    (M::ReadsMover, &["404.1"], &[SCN]),
    (M::SkipsCast, &["603.4"], &[SCN]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntalliedMove, "gx-core::act::tally"),
    (M::CountsTokens, "gx-core::act::tally"),
    (M::ReadsMover, "gx-core::act::tally"),
    (M::SkipsCast, "gx-core::act::tally"),
];
