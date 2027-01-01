// group: DelayedHoldFollowsCard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::delayed_hold_follows_card`: the engine points
//! for the object a delayed trigger holds (CR 603.7c, 400.7, 603.4). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    DelayedHoldFollowsCard;
    /// A delayed trigger finds its held card in whatever zone it is in when it
    /// fires, though the object it held left the zone it was in and is a new
    /// object (wrong, CR 603.7c, 400.7).
    HoldFollowsCard,
    /// "If the player hasn't played the card" is not asked as the end step begins: the trigger goes on
    /// the stack though it holds nothing any more (wrong, CR 603.4).
    HeldIfAskedLate,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HoldFollowsCard, "delayed-hold-follows-card"),
    (M::HeldIfAskedLate, "held-if-asked-on-resolution-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HoldFollowsCard,
        &["603.7c"],
        &[
            "a-real-dies-trigger-returns-nothing-if-its-card-left-the-graveyard",
            "a-real-aura-whose-card-left-the-graveyard-is-not-returned",
            "a-real-revealed-land-that-came-back-is-not-sacrificed",
        ],
    ),
    (
        M::HeldIfAskedLate,
        &["603.4"],
        &[
            "a-real-card-exiled-from-a-hand-and-played-triggers-nothing-at-the-end-step",
            "a-real-spell-taken-from-a-hand-and-cast-is-not-given-back",
            "a-real-permission-over-three-cards-all-played-makes-no-token",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HoldFollowsCard, "gx-core::trigger::held"),
    (M::HeldIfAskedLate, "gx-core::trigger::held"),
];
